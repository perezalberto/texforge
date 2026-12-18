use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use crate::ast::*;
use crate::module::*;
use crate::png::{write_gray_png, write_rgb_png, write_rgba_png};
use crate::span::{Span, TexforgeError};
use crate::texture::*;
use crate::value::*;

enum ControlFlow {
    None,
    Return(Value),
    Break,
    Continue,
}

struct ClosureGrayShader {
    fn_val: Rc<FnValue>,
    interpreter: RefCell<Interpreter>,
}

impl GrayShader for ClosureGrayShader {
    fn eval(&self, u: f64, v: f64) -> Result<f64, TexforgeError> {
        let res = self
            .interpreter
            .borrow_mut()
            .call_fn_value(&self.fn_val, vec![Value::Number(u), Value::Number(v)])?;
        res.as_number()
    }
}

struct ClosurePixelShader {
    fn_val: Rc<FnValue>,
    interpreter: RefCell<Interpreter>,
}

struct TileableGrayShader {
    fn_val: Rc<FnValue>,
    interpreter: RefCell<Interpreter>,
}

impl PixelShader for ClosurePixelShader {
    fn eval(&self, u: f64, v: f64) -> Result<PixelValue, TexforgeError> {
        let res = self
            .interpreter
            .borrow_mut()
            .call_fn_value(&self.fn_val, vec![Value::Number(u), Value::Number(v)])?;
        value_to_pixel(&res)
    }
}

impl GrayShader for TileableGrayShader {
    fn eval(&self, u: f64, v: f64) -> Result<f64, TexforgeError> {
        let mut interpreter = self.interpreter.borrow_mut();
        let sample = |interpreter: &mut Interpreter, x: f64, y: f64| {
            interpreter
                .call_fn_value(&self.fn_val, vec![Value::Number(x), Value::Number(y)])?
                .as_number()
        };
        let fade = |t: f64| t * t * (3.0 - 2.0 * t);
        let top_left = sample(&mut interpreter, u, v)?;
        let top_right = sample(&mut interpreter, u - 1.0, v)?;
        let bottom_left = sample(&mut interpreter, u, v - 1.0)?;
        let bottom_right = sample(&mut interpreter, u - 1.0, v - 1.0)?;
        let tx = fade(u);
        let ty = fade(v);
        let top = top_left + (top_right - top_left) * tx;
        let bottom = bottom_left + (bottom_right - bottom_left) * tx;
        Ok(top + (bottom - top) * ty)
    }
}

pub struct Interpreter {
    env: EnvRef,
    default_out_dir: PathBuf,
    pub exported_files: Vec<PathBuf>,
    pub logs: Vec<String>,
    capture_logs: bool,
}

impl Interpreter {
    pub fn new(default_out_dir: PathBuf) -> Self {
        let env = Env::new_root();
        let mut interp = Self {
            env,
            default_out_dir,
            exported_files: Vec::new(),
            logs: Vec::new(),
            capture_logs: false,
        };
        interp.register_builtins();
        interp
    }

    pub fn new_with_captured_logs(default_out_dir: PathBuf) -> Self {
        let mut interp = Self::new(default_out_dir);
        interp.capture_logs = true;
        interp
    }

    fn detached() -> Self {
        Self {
            env: Env::new_root(),
            default_out_dir: PathBuf::from("out"),
            exported_files: Vec::new(),
            logs: Vec::new(),
            capture_logs: false,
        }
    }

    fn resolve_module_value(&self, value: Value) -> Value {
        match value {
            Value::ModuleBinding { env, name } => env.borrow().get(&name).unwrap_or(Value::Null),
            other => other,
        }
    }

    pub fn run_program(&mut self, program: &Program) -> Result<(), TexforgeError> {
        if let Some(loaded) = &program.loaded {
            return self.run_loaded_program(loaded);
        }
        self.hoist_functions_and_classes(&program.stmts, &self.env.clone())?;
        for stmt in &program.stmts {
            match self.exec_stmt(stmt)? {
                ControlFlow::None => {}
                ControlFlow::Return(_) => {
                    return Err(TexforgeError::runtime(
                        "'return' outside of function",
                        Some(stmt.span),
                    ));
                }
                ControlFlow::Break | ControlFlow::Continue => {
                    return Err(TexforgeError::runtime(
                        "Loop control statement outside of loop",
                        Some(stmt.span),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Evaluates the bundled standard library once, then runs every module in
    /// dependency order with its own lexical environment for module top-level
    /// bindings and imports.
    pub fn run_loaded_program(&mut self, loaded: &LoadedProgram) -> Result<(), TexforgeError> {
        let saved_env = self.env.clone();
        let stdlib = crate::parse(include_str!("stdlib.tfg"))?;
        self.hoist_functions_and_classes(&stdlib.stmts, &self.env.clone())?;
        for stmt in &stdlib.stmts {
            match self.exec_stmt(stmt)? {
                ControlFlow::None => {}
                ControlFlow::Return(_) | ControlFlow::Break | ControlFlow::Continue => {
                    return Err(TexforgeError::runtime(
                        "Invalid control flow in standard library",
                        Some(stmt.span),
                    ));
                }
            }
        }
        let base_env = self.env.clone();
        let mut exports_cache: HashMap<usize, HashMap<String, Value>> = HashMap::new();

        for &id in &loaded.order {
            let module = &loaded.modules[id];
            let module_env = Env::child(base_env.clone());
            self.env = module_env.clone();

            for import in &module.imports {
                let dep = exports_cache.get(&import.module).cloned().ok_or_else(|| {
                    TexforgeError::runtime("Imported module was not initialized", None)
                })?;
                if let Some(default_name) = &import.default {
                    let value = dep.get("default").cloned().unwrap_or(Value::Null);
                    self.env
                        .borrow_mut()
                        .define(default_name.clone(), value, true);
                }
                if let Some(namespace_name) = &import.namespace {
                    let value = Value::Object(Rc::new(RefCell::new(dep.clone())));
                    self.env
                        .borrow_mut()
                        .define(namespace_name.clone(), value, true);
                }
                for (imported, local) in &import.named {
                    let value = dep.get(imported).cloned().unwrap_or(Value::Null);
                    self.env.borrow_mut().define(local.clone(), value, true);
                }
            }

            self.hoist_functions_and_classes(&module.stmts, &self.env.clone())?;
            for stmt in &module.stmts {
                match self.exec_stmt(stmt)? {
                    ControlFlow::None => {}
                    ControlFlow::Return(_) => {
                        return Err(TexforgeError::runtime(
                            "'return' outside of function",
                            Some(stmt.span),
                        ));
                    }
                    ControlFlow::Break | ControlFlow::Continue => {
                        return Err(TexforgeError::runtime(
                            "Loop control statement outside of loop",
                            Some(stmt.span),
                        ));
                    }
                }
            }

            let mut exports: HashMap<String, Value> = HashMap::new();
            for &dep_id in &module.reexport_all {
                if let Some(dep) = exports_cache.get(&dep_id) {
                    for (name, value) in dep {
                        if name != "default" {
                            exports.entry(name.clone()).or_insert_with(|| value.clone());
                        }
                    }
                }
            }
            for exp in &module.exports {
                match &exp.source {
                    ExportSource::Local(local) => {
                        if self.env.borrow().get(local).is_some() {
                            let alias = Value::ModuleBinding {
                                env: self.env.clone(),
                                name: local.clone(),
                            };
                            exports.insert(exp.exported.clone(), alias);
                        }
                    }
                    ExportSource::Reexport {
                        module: dep_id,
                        imported,
                    } => {
                        if let Some(dep) = exports_cache.get(dep_id)
                            && let Some(value) = dep.get(imported)
                        {
                            exports.insert(exp.exported.clone(), value.clone());
                        }
                    }
                    ExportSource::Namespace { module: dep_id } => {
                        let map = exports_cache.get(dep_id).cloned().unwrap_or_default();
                        exports.insert(
                            exp.exported.clone(),
                            Value::Object(Rc::new(RefCell::new(map))),
                        );
                    }
                    ExportSource::DefaultExpr => {
                        if let Some(expr) = &module.default_expr {
                            let value = self.eval_expr(expr)?;
                            exports.insert(exp.exported.clone(), value);
                        }
                    }
                }
            }
            if let Some(expr) = &module.default_expr
                && !exports.contains_key("default")
            {
                let value = self.eval_expr(expr)?;
                exports.insert("default".to_string(), value);
            }
            exports_cache.insert(id, exports);
        }
        self.env = saved_env;
        Ok(())
    }

    fn type_expr_name(te: &TypeExpr) -> Option<&str> {
        match te {
            TypeExpr::Named(n) => Some(n.as_str()),
            TypeExpr::Generic { name, .. } => Some(name.as_str()),
            _ => None,
        }
    }

    fn hoist_functions_and_classes(
        &mut self,
        stmts: &[Stmt],
        env: &EnvRef,
    ) -> Result<(), TexforgeError> {
        let mut defined_classes: Vec<Rc<ClassDef>> = Vec::new();
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::FnDecl {
                    name, params, body, ..
                } => {
                    let fn_val = Rc::new(FnValue {
                        name: name.clone(),
                        params: params.clone(),
                        body: body.clone(),
                        env: env.clone(),
                    });
                    env.borrow_mut()
                        .define(name.clone(), Value::Function(fn_val), true);
                }
                StmtKind::ClassDecl {
                    name,
                    is_abstract,
                    extends,
                    fields,
                    constructor,
                    methods,
                    ..
                } => {
                    let base = if let Some(ext) = extends.first() {
                        let bname = Self::type_expr_name(ext).ok_or_else(|| {
                            TexforgeError::runtime(
                                "Unsupported base class expression",
                                Some(stmt.span),
                            )
                        })?;
                        match env.borrow().get(bname) {
                            Some(Value::Class(c)) => vec![c],
                            _ => {
                                return Err(TexforgeError::runtime(
                                    format!("Unknown base class '{}'", bname),
                                    Some(stmt.span),
                                ));
                            }
                        }
                    } else {
                        Vec::new()
                    };
                    let mut fields_out = Vec::new();
                    let mut static_fields = Vec::new();
                    for f in fields {
                        let def = FieldDef {
                            name: f.name.clone(),
                            init: f.init.clone(),
                            is_readonly: f.is_readonly,
                            visibility: f.visibility,
                        };
                        if f.is_static {
                            static_fields.push(def);
                        } else {
                            fields_out.push(def);
                        }
                    }
                    let mut method_map = HashMap::new();
                    let mut static_methods = HashMap::new();
                    let mut getters = HashMap::new();
                    let mut setters = HashMap::new();
                    let mut static_getters = HashMap::new();
                    let mut static_setters = HashMap::new();
                    for m in methods {
                        let def = MethodDef {
                            name: m.name.clone(),
                            params: m.params.clone(),
                            body: m.body.clone(),
                            visibility: m.visibility,
                            is_static: m.is_static,
                            is_abstract: m.is_abstract,
                            kind: m.kind,
                        };
                        match m.kind {
                            MethodKind::Getter => {
                                if m.is_static {
                                    static_getters.insert(m.name.clone(), def);
                                } else {
                                    getters.insert(m.name.clone(), def);
                                }
                            }
                            MethodKind::Setter => {
                                if m.is_static {
                                    static_setters.insert(m.name.clone(), def);
                                } else {
                                    setters.insert(m.name.clone(), def);
                                }
                            }
                            MethodKind::Method => {
                                if m.is_static {
                                    static_methods.insert(m.name.clone(), def);
                                } else {
                                    method_map.insert(m.name.clone(), def);
                                }
                            }
                        }
                    }
                    let class_def = Rc::new(ClassDef {
                        name: name.clone(),
                        extends: base,
                        is_abstract: *is_abstract,
                        fields: fields_out,
                        constructor: constructor
                            .as_ref()
                            .map(|c| (c.visibility, c.params.clone(), c.body.clone())),
                        methods: method_map,
                        static_fields,
                        static_values: RefCell::new(HashMap::new()),
                        static_methods,
                        getters,
                        setters,
                        static_getters,
                        static_setters,
                        env: env.clone(),
                    });
                    env.borrow_mut()
                        .define(name.clone(), Value::Class(class_def.clone()), true);
                    defined_classes.push(class_def);
                }
                _ => {}
            }
        }
        for cls in defined_classes {
            self.initialize_static_fields(&cls)?;
        }
        Ok(())
    }

    fn initialize_static_fields(&mut self, cls: &Rc<ClassDef>) -> Result<(), TexforgeError> {
        for f in &cls.static_fields {
            let val = if let Some(init) = &f.init {
                let saved = self.env.clone();
                let static_env = Env::child(cls.env.clone());
                static_env
                    .borrow_mut()
                    .define("this".into(), Value::Class(cls.clone()), true);
                self.env = static_env;
                let res = self.eval_expr(init);
                self.env = saved;
                res?
            } else {
                Value::Null
            };
            cls.static_values.borrow_mut().insert(f.name.clone(), val);
        }
        Ok(())
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> Result<ControlFlow, TexforgeError> {
        match &stmt.kind {
            StmtKind::VarDecl {
                is_const,
                name,
                init,
                ..
            } => {
                let val = match init {
                    Some(e) => self.eval_expr(e)?,
                    None => Value::Null,
                };
                self.env.borrow_mut().define(name.clone(), val, *is_const);
                Ok(ControlFlow::None)
            }
            StmtKind::FnDecl { .. }
            | StmtKind::ClassDecl { .. }
            | StmtKind::InterfaceDecl { .. }
            | StmtKind::TypeAlias { .. } => Ok(ControlFlow::None),
            StmtKind::Import { .. } => Err(TexforgeError::runtime(
                "'import' is only allowed at module top level",
                Some(stmt.span),
            )),
            StmtKind::Export(_)
            | StmtKind::ExportNamed(_)
            | StmtKind::ExportNamedFrom { .. }
            | StmtKind::ExportAll { .. }
            | StmtKind::ExportDefault(_)
            | StmtKind::ExportDefaultDecl(_) => Err(TexforgeError::runtime(
                "'export' is only allowed at module top level",
                Some(stmt.span),
            )),
            StmtKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = self.eval_expr(cond)?;
                if c.is_truthy() {
                    self.exec_block(then_branch)
                } else if let Some(eb) = else_branch {
                    self.exec_block(eb)
                } else {
                    Ok(ControlFlow::None)
                }
            }
            StmtKind::While { cond, body } => {
                while self.eval_expr(cond)?.is_truthy() {
                    match self.exec_block(body)? {
                        ControlFlow::None | ControlFlow::Continue => {}
                        ControlFlow::Break => break,
                        ret @ ControlFlow::Return(_) => return Ok(ret),
                    }
                }
                Ok(ControlFlow::None)
            }
            StmtKind::For {
                init,
                cond,
                step,
                body,
            } => {
                let saved = self.env.clone();
                self.env = Env::child(saved.clone());
                let res = (|| -> Result<ControlFlow, TexforgeError> {
                    if let Some(i) = init {
                        self.exec_stmt(i)?;
                    }
                    loop {
                        if let Some(c) = cond {
                            if !self.eval_expr(c)?.is_truthy() {
                                break;
                            }
                        }
                        match self.exec_block(body)? {
                            ControlFlow::None | ControlFlow::Continue => {}
                            ControlFlow::Break => break,
                            ret @ ControlFlow::Return(_) => return Ok(ret),
                        }
                        if let Some(st) = step {
                            self.eval_expr(st)?;
                        }
                    }
                    Ok(ControlFlow::None)
                })();
                self.env = saved;
                res
            }
            StmtKind::ForOf {
                is_const,
                name,
                iterable,
                body,
            } => {
                let iter_val = self.eval_expr(iterable)?;
                let items: Vec<Value> = match iter_val {
                    Value::Array(arr) => arr.borrow().clone(),
                    Value::String(s) => s.chars().map(|c| Value::String(c.to_string())).collect(),
                    other => {
                        return Err(TexforgeError::runtime(
                            format!("Cannot iterate over {:?}", other),
                            Some(stmt.span),
                        ));
                    }
                };
                for item in items {
                    let saved = self.env.clone();
                    let loop_env = Env::child(saved.clone());
                    loop_env.borrow_mut().define(name.clone(), item, *is_const);
                    self.env = loop_env;
                    let cf = self.exec_stmts_in_current_env(body);
                    self.env = saved;
                    match cf? {
                        ControlFlow::None | ControlFlow::Continue => {}
                        ControlFlow::Break => break,
                        ret @ ControlFlow::Return(_) => return Ok(ret),
                    }
                }
                Ok(ControlFlow::None)
            }
            StmtKind::Return(expr) => {
                let val = match expr {
                    Some(e) => self.eval_expr(e)?,
                    None => Value::Null,
                };
                Ok(ControlFlow::Return(val))
            }
            StmtKind::Break => Ok(ControlFlow::Break),
            StmtKind::Continue => Ok(ControlFlow::Continue),
            StmtKind::Block(stmts) => self.exec_block(stmts),
            StmtKind::ExprStmt(expr) => {
                self.eval_expr(expr)?;
                Ok(ControlFlow::None)
            }
        }
    }

    fn exec_block(&mut self, stmts: &[Stmt]) -> Result<ControlFlow, TexforgeError> {
        let saved = self.env.clone();
        self.env = Env::child(saved.clone());
        let res = self.exec_stmts_in_current_env(stmts);
        self.env = saved;
        res
    }

    fn exec_stmts_in_current_env(&mut self, stmts: &[Stmt]) -> Result<ControlFlow, TexforgeError> {
        self.hoist_functions_and_classes(stmts, &self.env.clone())?;
        for stmt in stmts {
            let cf = self.exec_stmt(stmt)?;
            if !matches!(cf, ControlFlow::None) {
                return Ok(cf);
            }
        }
        Ok(ControlFlow::None)
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<Value, TexforgeError> {
        match &expr.kind {
            ExprKind::Number(n) => Ok(Value::Number(*n)),
            ExprKind::String(s) => Ok(Value::String(s.clone())),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Null => Ok(Value::Null),
            ExprKind::Ident(name) => self.env.borrow().get(name).ok_or_else(|| {
                TexforgeError::runtime(format!("Undefined variable '{}'", name), Some(expr.span))
            }),
            ExprKind::This => self.env.borrow().get("this").ok_or_else(|| {
                TexforgeError::runtime("'this' used outside of class", Some(expr.span))
            }),
            ExprKind::Super => Err(TexforgeError::runtime(
                "'super' must be called or accessed as a property",
                Some(expr.span),
            )),
            ExprKind::Array(items) | ExprKind::Tuple(items) => {
                let mut vals = Vec::with_capacity(items.len());
                for it in items {
                    vals.push(self.eval_expr(it)?);
                }
                Ok(Value::Array(Rc::new(RefCell::new(vals))))
            }
            ExprKind::Object(props) => {
                let mut map = HashMap::new();
                for p in props {
                    match p {
                        ObjectProp::KeyValue { key, value } => {
                            let v = self.eval_expr(value)?;
                            map.insert(key.clone(), v);
                        }
                        ObjectProp::Shorthand(name) => {
                            let v = self.env.borrow().get(name).ok_or_else(|| {
                                TexforgeError::runtime(
                                    format!("Undefined variable '{}'", name),
                                    Some(expr.span),
                                )
                            })?;
                            map.insert(name.clone(), v);
                        }
                        ObjectProp::Spread(e) => {
                            if let Value::Object(src) = self.eval_expr(e)? {
                                let entries: Vec<(String, Value)> = src
                                    .borrow()
                                    .iter()
                                    .map(|(k, v)| (k.clone(), v.clone()))
                                    .collect();
                                for (k, v) in entries {
                                    map.insert(k, self.resolve_module_value(v));
                                }
                            } else {
                                return Err(TexforgeError::runtime(
                                    "Spread operand must be an object",
                                    Some(expr.span),
                                ));
                            }
                        }
                    }
                }
                Ok(Value::Object(Rc::new(RefCell::new(map))))
            }
            ExprKind::Unary { op, expr: inner } => {
                let val = self.eval_expr(inner)?;
                match op {
                    UnaryOp::Not => Ok(Value::Bool(!val.is_truthy())),
                    UnaryOp::Plus => Ok(val),
                    UnaryOp::Neg => eval_unary_neg(val, expr.span),
                }
            }
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::And => {
                    let l = self.eval_expr(left)?;
                    if !l.is_truthy() {
                        Ok(Value::Bool(false))
                    } else {
                        Ok(Value::Bool(self.eval_expr(right)?.is_truthy()))
                    }
                }
                BinaryOp::Or => {
                    let l = self.eval_expr(left)?;
                    if l.is_truthy() {
                        Ok(Value::Bool(true))
                    } else {
                        Ok(Value::Bool(self.eval_expr(right)?.is_truthy()))
                    }
                }
                _ => {
                    let l = self.eval_expr(left)?;
                    let r = self.eval_expr(right)?;
                    eval_binary(*op, l, r, expr.span)
                }
            },
            ExprKind::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                if self.eval_expr(cond)?.is_truthy() {
                    self.eval_expr(then_expr)
                } else {
                    self.eval_expr(else_expr)
                }
            }
            ExprKind::Assign { target, op, value } => {
                let rhs = self.eval_expr(value)?;
                match &target.kind {
                    ExprKind::Ident(name) => {
                        let new_val = if *op == AssignOp::Assign {
                            rhs
                        } else {
                            let cur = self.env.borrow().get(name).ok_or_else(|| {
                                TexforgeError::runtime(
                                    format!("Undefined variable '{}'", name),
                                    Some(expr.span),
                                )
                            })?;
                            apply_assign_op(*op, cur, rhs, expr.span)?
                        };
                        self.env.borrow_mut().assign(name, new_val.clone())?;
                        Ok(new_val)
                    }
                    ExprKind::Member { object, property } => {
                        let obj = self.eval_expr(object)?;
                        match obj {
                            Value::Object(map) => {
                                let new_val = if *op == AssignOp::Assign {
                                    rhs
                                } else {
                                    let cur =
                                        map.borrow().get(property).cloned().unwrap_or(Value::Null);
                                    apply_assign_op(*op, cur, rhs, expr.span)?
                                };
                                map.borrow_mut().insert(property.clone(), new_val.clone());
                                Ok(new_val)
                            }
                            Value::Instance(inst) => {
                                let cls = inst.borrow().class.clone();
                                if let Some((owner, setter)) = Self::find_setter(&cls, property) {
                                    let new_val = if *op == AssignOp::Assign {
                                        rhs
                                    } else {
                                        let cur = self.get_member(
                                            Value::Instance(inst.clone()),
                                            property,
                                            expr.span,
                                        )?;
                                        apply_assign_op(*op, cur, rhs, expr.span)?
                                    };
                                    self.invoke_method_def(
                                        &owner,
                                        &setter,
                                        Value::Instance(inst.clone()),
                                        vec![new_val.clone()],
                                        expr.span,
                                    )?;
                                    Ok(new_val)
                                } else if let Some((_, field)) = Self::find_field(&cls, property) {
                                    let new_val = if *op == AssignOp::Assign {
                                        rhs
                                    } else {
                                        let cur = inst
                                            .borrow()
                                            .fields
                                            .get(property)
                                            .cloned()
                                            .unwrap_or(Value::Null);
                                        apply_assign_op(*op, cur, rhs, expr.span)?
                                    };
                                    let in_ctor = self
                                        .env
                                        .borrow()
                                        .get("__in_constructor")
                                        .map(|v| v.is_truthy())
                                        .unwrap_or(false);
                                    if field.is_readonly && !in_ctor {
                                        return Err(TexforgeError::runtime(
                                            format!(
                                                "Cannot assign to readonly field '{}'",
                                                property
                                            ),
                                            Some(expr.span),
                                        ));
                                    }
                                    inst.borrow_mut()
                                        .fields
                                        .insert(property.clone(), new_val.clone());
                                    Ok(new_val)
                                } else {
                                    Err(TexforgeError::runtime(
                                        format!(
                                            "Instance of '{}' has no writable property '{}'",
                                            cls.name, property
                                        ),
                                        Some(expr.span),
                                    ))
                                }
                            }
                            Value::Class(cls) => {
                                if let Some((owner, setter)) =
                                    Self::find_static_setter(&cls, property)
                                {
                                    let new_val = if *op == AssignOp::Assign {
                                        rhs
                                    } else {
                                        let cur = self.get_member(
                                            Value::Class(cls.clone()),
                                            property,
                                            expr.span,
                                        )?;
                                        apply_assign_op(*op, cur, rhs, expr.span)?
                                    };
                                    self.invoke_method_def(
                                        &owner,
                                        &setter,
                                        Value::Class(cls),
                                        vec![new_val.clone()],
                                        expr.span,
                                    )?;
                                    Ok(new_val)
                                } else if let Some((owner, field)) =
                                    Self::find_static_field(&cls, property)
                                {
                                    if field.is_readonly {
                                        return Err(TexforgeError::runtime(
                                            format!(
                                                "Cannot assign to readonly static field '{}'",
                                                property
                                            ),
                                            Some(expr.span),
                                        ));
                                    }
                                    let cur = owner
                                        .static_values
                                        .borrow()
                                        .get(property)
                                        .cloned()
                                        .unwrap_or(Value::Null);
                                    let new_val = if *op == AssignOp::Assign {
                                        rhs
                                    } else {
                                        apply_assign_op(*op, cur, rhs, expr.span)?
                                    };
                                    owner
                                        .static_values
                                        .borrow_mut()
                                        .insert(property.clone(), new_val.clone());
                                    Ok(new_val)
                                } else {
                                    Err(TexforgeError::runtime(
                                        format!(
                                            "Class '{}' has no writable static property '{}'",
                                            cls.name, property
                                        ),
                                        Some(expr.span),
                                    ))
                                }
                            }
                            other => Err(TexforgeError::runtime(
                                format!("Cannot set property '{}' on {:?}", property, other),
                                Some(expr.span),
                            )),
                        }
                    }
                    ExprKind::Index { object, index } => {
                        let obj = self.eval_expr(object)?;
                        let idx_val = self.eval_expr(index)?;
                        match obj {
                            Value::Array(arr) => {
                                let idx = idx_val.as_number()? as isize;
                                let mut borrow = arr.borrow_mut();
                                if idx < 0 || idx as usize >= borrow.len() {
                                    return Err(TexforgeError::runtime(
                                        format!("Array index {} out of bounds", idx),
                                        Some(expr.span),
                                    ));
                                }
                                let u = idx as usize;
                                let new_val = if *op == AssignOp::Assign {
                                    rhs
                                } else {
                                    apply_assign_op(*op, borrow[u].clone(), rhs, expr.span)?
                                };
                                borrow[u] = new_val.clone();
                                Ok(new_val)
                            }
                            other => Err(TexforgeError::runtime(
                                format!("Cannot index-assign {:?}", other),
                                Some(expr.span),
                            )),
                        }
                    }
                    _ => Err(TexforgeError::runtime(
                        "Invalid assignment target",
                        Some(expr.span),
                    )),
                }
            }
            ExprKind::Call { callee, args } => {
                // Handle `super(...)` constructor call
                if matches!(callee.kind, ExprKind::Super) {
                    let mut arg_vals = Vec::with_capacity(args.len());
                    for a in args {
                        arg_vals.push(self.eval_expr(a)?);
                    }
                    let this_val = self.env.borrow().get("this").ok_or_else(|| {
                        TexforgeError::runtime(
                            "'super()' used outside constructor",
                            Some(expr.span),
                        )
                    })?;
                    let super_class = self.env.borrow().get("__super_class").ok_or_else(|| {
                        TexforgeError::runtime("No base class for 'super()'", Some(expr.span))
                    })?;
                    if let (Value::Instance(inst), Value::Class(base_def)) = (this_val, super_class)
                    {
                        self.run_class_constructor(&base_def, inst, arg_vals)?;
                    }
                    return Ok(Value::Null);
                }

                // Handle `super.method(...)`
                if let ExprKind::Member { object, property } = &callee.kind {
                    if matches!(object.kind, ExprKind::Super) {
                        let mut arg_vals = Vec::with_capacity(args.len());
                        for a in args {
                            arg_vals.push(self.eval_expr(a)?);
                        }
                        let this_val = self.env.borrow().get("this").ok_or_else(|| {
                            TexforgeError::runtime("'super' used outside method", Some(expr.span))
                        })?;
                        let super_class =
                            self.env.borrow().get("__super_class").ok_or_else(|| {
                                TexforgeError::runtime("No base class for 'super'", Some(expr.span))
                            })?;
                        if let (Value::Instance(inst), Value::Class(base_def)) =
                            (this_val, super_class)
                        {
                            return self.call_method_on_class(
                                &base_def, inst, property, arg_vals, expr.span,
                            );
                        }
                    }
                }

                let callee_val = self.eval_expr(callee)?;
                let mut arg_vals = Vec::with_capacity(args.len());
                for a in args {
                    arg_vals.push(self.eval_expr(a)?);
                }
                self.call_value(callee_val, arg_vals, expr.span)
            }
            ExprKind::New { callee, args, .. } => {
                let raw_callee = self.eval_expr(callee)?;
                let callee_val = self.resolve_module_value(raw_callee);
                let cls = match callee_val {
                    Value::Class(c) => c,
                    _ => {
                        return Err(TexforgeError::runtime(
                            "Expression after 'new' is not a class",
                            Some(expr.span),
                        ));
                    }
                };
                if cls.is_abstract {
                    return Err(TexforgeError::runtime(
                        format!("Cannot instantiate abstract class '{}'", cls.name),
                        Some(expr.span),
                    ));
                }
                let mut arg_vals = Vec::with_capacity(args.len());
                for a in args {
                    arg_vals.push(self.eval_expr(a)?);
                }
                self.instantiate_class(&cls, arg_vals)
            }
            ExprKind::Member { object, property } => {
                if matches!(object.kind, ExprKind::Super) {
                    let this_val = self.env.borrow().get("this").ok_or_else(|| {
                        TexforgeError::runtime("'super' used outside class", Some(expr.span))
                    })?;
                    let super_val = self.env.borrow().get("__super_class").ok_or_else(|| {
                        TexforgeError::runtime("No base class for 'super'", Some(expr.span))
                    })?;
                    let base = match super_val {
                        Value::Class(b) => b,
                        other => {
                            return Err(TexforgeError::runtime(
                                format!("Invalid super class value {:?}", other),
                                Some(expr.span),
                            ));
                        }
                    };
                    return match this_val.clone() {
                        Value::Instance(inst) => {
                            if let Some(v) = inst.borrow().fields.get(property).cloned() {
                                return Ok(v);
                            }
                            if let Some((owner, getter)) = Self::find_getter(&base, property) {
                                return self.invoke_method_def(
                                    &owner,
                                    &getter,
                                    this_val,
                                    Vec::new(),
                                    expr.span,
                                );
                            }
                            if Self::find_method(&base, property).is_some() {
                                return Ok(Value::BoundMethod {
                                    receiver: inst,
                                    class_def: base,
                                    method_name: property.clone(),
                                });
                            }
                            Err(TexforgeError::runtime(
                                format!("Base class has no member '{}'", property),
                                Some(expr.span),
                            ))
                        }
                        Value::Class(_) => {
                            if let Some((owner, _)) = Self::find_static_field(&base, property) {
                                if let Some(v) = owner.static_values.borrow().get(property).cloned()
                                {
                                    return Ok(v);
                                }
                            }
                            if let Some((owner, getter)) = Self::find_static_getter(&base, property)
                            {
                                return self.invoke_method_def(
                                    &owner,
                                    &getter,
                                    this_val,
                                    Vec::new(),
                                    expr.span,
                                );
                            }
                            if Self::find_static_method(&base, property).is_some() {
                                return Ok(Value::BoundStaticMethod {
                                    class_def: base,
                                    method_name: property.clone(),
                                });
                            }
                            Err(TexforgeError::runtime(
                                format!("Base class has no static member '{}'", property),
                                Some(expr.span),
                            ))
                        }
                        other => Err(TexforgeError::runtime(
                            format!("Cannot access '{}' on {:?}", property, other),
                            Some(expr.span),
                        )),
                    };
                }
                let obj = self.eval_expr(object)?;
                self.get_member(obj, property, expr.span)
            }
            ExprKind::Index { object, index } => {
                let obj = self.eval_expr(object)?;
                let idx = self.eval_expr(index)?;
                match obj {
                    Value::Array(arr) => {
                        let i = idx.as_number()? as isize;
                        let borrow = arr.borrow();
                        if i < 0 || i as usize >= borrow.len() {
                            Err(TexforgeError::runtime(
                                format!("Index {} out of bounds (len {})", i, borrow.len()),
                                Some(expr.span),
                            ))
                        } else {
                            Ok(borrow[i as usize].clone())
                        }
                    }
                    Value::String(s) => {
                        let i = idx.as_number()? as isize;
                        if i < 0 || i as usize >= s.chars().count() {
                            Err(TexforgeError::runtime(
                                format!("String index {} out of bounds", i),
                                Some(expr.span),
                            ))
                        } else {
                            Ok(Value::String(
                                s.chars().nth(i as usize).unwrap().to_string(),
                            ))
                        }
                    }
                    Value::Object(map) => {
                        let key = idx.as_string()?;
                        let value = map.borrow().get(&key).cloned().unwrap_or(Value::Null);
                        Ok(self.resolve_module_value(value))
                    }
                    other => Err(TexforgeError::runtime(
                        format!("Cannot index {:?}", other),
                        Some(expr.span),
                    )),
                }
            }
            ExprKind::Match { subject, arms } => {
                let value = self.eval_expr(subject)?;
                for arm in arms {
                    let matched = arm.patterns.iter().any(|pattern| match pattern {
                        MatchPattern::Wildcard => true,
                        MatchPattern::Number(n) => match &value {
                            Value::Number(v) => (v - n).abs() < 1e-12,
                            _ => false,
                        },
                        MatchPattern::String(s) => matches!(&value, Value::String(v) if v == s),
                        MatchPattern::Bool(b) => matches!(&value, Value::Bool(v) if v == b),
                        MatchPattern::Null => matches!(value, Value::Null),
                    });
                    if matched {
                        return self.eval_expr(&arm.body);
                    }
                }
                Err(TexforgeError::runtime(
                    format!("No match arm matched value {}", value.display_str()),
                    Some(expr.span),
                ))
            }
            ExprKind::ArrowFn { params, body, .. } => {
                let stmts = match body {
                    ArrowBody::Expr(e) => vec![Stmt {
                        span: e.span,
                        kind: StmtKind::Return(Some((**e).clone())),
                    }],
                    ArrowBody::Block(s) => s.clone(),
                };
                let fn_val = Rc::new(FnValue {
                    name: "<lambda>".to_string(),
                    params: params.clone(),
                    body: stmts,
                    env: self.env.clone(),
                });
                Ok(Value::Function(fn_val))
            }
        }
    }

    fn find_field(cls: &Rc<ClassDef>, name: &str) -> Option<(Rc<ClassDef>, FieldDef)> {
        let mut cur = Some(cls.clone());
        while let Some(c) = cur {
            if let Some(f) = c.fields.iter().find(|f| f.name == name) {
                return Some((c.clone(), f.clone()));
            }
            cur = c.extends.first().cloned();
        }
        None
    }

    fn find_static_field(cls: &Rc<ClassDef>, name: &str) -> Option<(Rc<ClassDef>, FieldDef)> {
        let mut cur = Some(cls.clone());
        while let Some(c) = cur {
            if let Some(f) = c.static_fields.iter().find(|f| f.name == name) {
                return Some((c.clone(), f.clone()));
            }
            cur = c.extends.first().cloned();
        }
        None
    }

    fn find_method(cls: &Rc<ClassDef>, name: &str) -> Option<(Rc<ClassDef>, MethodDef)> {
        let mut cur = Some(cls.clone());
        while let Some(c) = cur {
            if let Some(m) = c.methods.get(name) {
                return Some((c.clone(), m.clone()));
            }
            cur = c.extends.first().cloned();
        }
        None
    }

    fn find_static_method(cls: &Rc<ClassDef>, name: &str) -> Option<(Rc<ClassDef>, MethodDef)> {
        let mut cur = Some(cls.clone());
        while let Some(c) = cur {
            if let Some(m) = c.static_methods.get(name) {
                return Some((c.clone(), m.clone()));
            }
            cur = c.extends.first().cloned();
        }
        None
    }

    fn find_getter(cls: &Rc<ClassDef>, name: &str) -> Option<(Rc<ClassDef>, MethodDef)> {
        let mut cur = Some(cls.clone());
        while let Some(c) = cur {
            if let Some(m) = c.getters.get(name) {
                return Some((c.clone(), m.clone()));
            }
            cur = c.extends.first().cloned();
        }
        None
    }

    fn find_static_getter(cls: &Rc<ClassDef>, name: &str) -> Option<(Rc<ClassDef>, MethodDef)> {
        let mut cur = Some(cls.clone());
        while let Some(c) = cur {
            if let Some(m) = c.static_getters.get(name) {
                return Some((c.clone(), m.clone()));
            }
            cur = c.extends.first().cloned();
        }
        None
    }

    fn find_setter(cls: &Rc<ClassDef>, name: &str) -> Option<(Rc<ClassDef>, MethodDef)> {
        let mut cur = Some(cls.clone());
        while let Some(c) = cur {
            if let Some(m) = c.setters.get(name) {
                return Some((c.clone(), m.clone()));
            }
            cur = c.extends.first().cloned();
        }
        None
    }

    fn find_static_setter(cls: &Rc<ClassDef>, name: &str) -> Option<(Rc<ClassDef>, MethodDef)> {
        let mut cur = Some(cls.clone());
        while let Some(c) = cur {
            if let Some(m) = c.static_setters.get(name) {
                return Some((c.clone(), m.clone()));
            }
            cur = c.extends.first().cloned();
        }
        None
    }

    fn invoke_method_def(
        &mut self,
        owner: &Rc<ClassDef>,
        method: &MethodDef,
        this_val: Value,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, TexforgeError> {
        let Some(body) = &method.body else {
            return Err(TexforgeError::runtime(
                format!("Abstract method '{}' has no implementation", method.name),
                Some(span),
            ));
        };
        let saved = self.env.clone();
        let m_env = Env::child(owner.env.clone());
        m_env.borrow_mut().define("this".into(), this_val, true);
        if let Some(base) = owner.extends.first() {
            m_env
                .borrow_mut()
                .define("__super_class".into(), Value::Class(base.clone()), true);
        }
        self.env = m_env;
        let res = (|| -> Result<Value, TexforgeError> {
            self.bind_params(&method.params, args)?;
            match self.exec_stmts_in_current_env(body)? {
                ControlFlow::Return(v) => Ok(v),
                _ => Ok(Value::Null),
            }
        })();
        self.env = saved;
        res
    }

    fn instantiate_class(
        &mut self,
        class_def: &Rc<ClassDef>,
        args: Vec<Value>,
    ) -> Result<Value, TexforgeError> {
        let inst = Rc::new(RefCell::new(InstanceValue {
            class: class_def.clone(),
            fields: HashMap::new(),
        }));
        // Initialize fields from base classes down to subclass
        let mut chain = Vec::new();
        let mut cur = Some(class_def.clone());
        while let Some(c) = cur {
            chain.push(c.clone());
            cur = c.extends.first().cloned();
        }
        chain.reverse();
        for cls in &chain {
            let saved = self.env.clone();
            let field_env = Env::child(cls.env.clone());
            field_env
                .borrow_mut()
                .define("this".into(), Value::Instance(inst.clone()), true);
            self.env = field_env;
            for f in &cls.fields {
                let val = match &f.init {
                    Some(e) => self.eval_expr(e)?,
                    None => Value::Null,
                };
                inst.borrow_mut().fields.insert(f.name.clone(), val);
            }
            self.env = saved;
        }
        self.run_class_constructor(class_def, inst.clone(), args)?;
        Ok(Value::Instance(inst))
    }

    fn run_class_constructor(
        &mut self,
        class_def: &Rc<ClassDef>,
        inst: Rc<RefCell<InstanceValue>>,
        args: Vec<Value>,
    ) -> Result<(), TexforgeError> {
        if let Some((_, params, body)) = &class_def.constructor {
            let saved = self.env.clone();
            let ctor_env = Env::child(class_def.env.clone());
            ctor_env
                .borrow_mut()
                .define("this".into(), Value::Instance(inst), true);
            ctor_env
                .borrow_mut()
                .define("__in_constructor".into(), Value::Bool(true), true);
            if let Some(base) = class_def.extends.first() {
                ctor_env.borrow_mut().define(
                    "__super_class".into(),
                    Value::Class(base.clone()),
                    true,
                );
            }
            self.env = ctor_env;
            let res = (|| -> Result<(), TexforgeError> {
                self.bind_params(params, args)?;
                let _ = self.exec_stmts_in_current_env(body)?;
                Ok(())
            })();
            self.env = saved;
            res?;
        } else if let Some(base) = class_def.extends.first() {
            self.run_class_constructor(base, inst, args)?;
        }
        Ok(())
    }

    fn call_method_on_class(
        &mut self,
        class_def: &Rc<ClassDef>,
        inst: Rc<RefCell<InstanceValue>>,
        method_name: &str,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, TexforgeError> {
        if let Some((owner, method)) = Self::find_method(class_def, method_name) {
            return self.invoke_method_def(&owner, &method, Value::Instance(inst), args, span);
        }
        Err(TexforgeError::runtime(
            format!(
                "Method '{}' not found on class '{}'",
                method_name, class_def.name
            ),
            Some(span),
        ))
    }

    fn call_static_method_on_class(
        &mut self,
        class_def: &Rc<ClassDef>,
        method_name: &str,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, TexforgeError> {
        if let Some((owner, method)) = Self::find_static_method(class_def, method_name) {
            return self.invoke_method_def(
                &owner,
                &method,
                Value::Class(class_def.clone()),
                args,
                span,
            );
        }
        Err(TexforgeError::runtime(
            format!(
                "Static method '{}' not found on class '{}'",
                method_name, class_def.name
            ),
            Some(span),
        ))
    }

    fn bind_params(&mut self, params: &[Param], args: Vec<Value>) -> Result<(), TexforgeError> {
        for (idx, param) in params.iter().enumerate() {
            let val = if idx < args.len() {
                args[idx].clone()
            } else if let Some(def) = &param.default {
                self.eval_expr(def)?
            } else {
                Value::Null
            };
            self.env.borrow_mut().define(param.name.clone(), val, false);
        }
        Ok(())
    }

    pub fn call_fn_value(
        &mut self,
        fn_val: &Rc<FnValue>,
        args: Vec<Value>,
    ) -> Result<Value, TexforgeError> {
        let saved = self.env.clone();
        self.env = Env::child(fn_val.env.clone());
        let res = (|| -> Result<Value, TexforgeError> {
            self.bind_params(&fn_val.params, args)?;
            match self.exec_stmts_in_current_env(&fn_val.body)? {
                ControlFlow::Return(v) => Ok(v),
                _ => Ok(Value::Null),
            }
        })();
        self.env = saved;
        res
    }

    fn call_value(
        &mut self,
        callee: Value,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, TexforgeError> {
        match callee {
            Value::Function(fn_val) => self.call_fn_value(&fn_val, args),
            Value::NativeFn { func, .. } => func(self, args),
            Value::BoundMethod {
                receiver,
                class_def,
                method_name,
            } => self.call_method_on_class(&class_def, receiver, &method_name, args, span),
            Value::BoundStaticMethod {
                class_def,
                method_name,
            } => self.call_static_method_on_class(&class_def, &method_name, args, span),
            Value::NativeMethod { receiver, name } => {
                self.call_native_method(*receiver, &name, args, span)
            }
            other => Err(TexforgeError::runtime(
                format!("Cannot call {:?}", other),
                Some(span),
            )),
        }
    }

    fn get_member(&mut self, obj: Value, prop: &str, span: Span) -> Result<Value, TexforgeError> {
        let obj = self.resolve_module_value(obj);
        match obj {
            Value::Object(ref map) => {
                let value = map.borrow().get(prop).cloned().unwrap_or(Value::Null);
                Ok(self.resolve_module_value(value))
            }
            Value::Instance(ref inst) => {
                if let Some(v) = inst.borrow().fields.get(prop).cloned() {
                    return Ok(v);
                }
                let cls = inst.borrow().class.clone();
                if let Some((owner, getter)) = Self::find_getter(&cls, prop) {
                    return self.invoke_method_def(
                        &owner,
                        &getter,
                        Value::Instance(inst.clone()),
                        Vec::new(),
                        span,
                    );
                }
                if let Some((owner, method)) = Self::find_method(&cls, prop) {
                    if method.body.is_none() {
                        return Err(TexforgeError::runtime(
                            format!("Abstract method '{}' has no implementation", prop),
                            Some(span),
                        ));
                    }
                    if owner.is_abstract && method.is_abstract {
                        return Err(TexforgeError::runtime(
                            format!("Abstract method '{}' has no implementation", prop),
                            Some(span),
                        ));
                    }
                    return Ok(Value::BoundMethod {
                        receiver: inst.clone(),
                        class_def: cls,
                        method_name: prop.to_string(),
                    });
                }
                Err(TexforgeError::runtime(
                    format!("Instance of '{}' has no member '{}'", cls.name, prop),
                    Some(span),
                ))
            }
            Value::Class(ref cls) => {
                if let Some((owner, _)) = Self::find_static_field(cls, prop) {
                    if let Some(value) = owner.static_values.borrow().get(prop).cloned() {
                        return Ok(value);
                    }
                }
                if let Some((owner, getter)) = Self::find_static_getter(cls, prop) {
                    return self.invoke_method_def(
                        &owner,
                        &getter,
                        Value::Class(cls.clone()),
                        Vec::new(),
                        span,
                    );
                }
                if let Some((_, method)) = Self::find_static_method(cls, prop) {
                    if method.body.is_none() {
                        return Err(TexforgeError::runtime(
                            format!("Abstract static method '{}' has no implementation", prop),
                            Some(span),
                        ));
                    }
                    return Ok(Value::BoundStaticMethod {
                        class_def: cls.clone(),
                        method_name: prop.to_string(),
                    });
                }
                Err(TexforgeError::runtime(
                    format!("Class '{}' has no static member '{}'", cls.name, prop),
                    Some(span),
                ))
            }
            Value::Array(ref arr) => match prop {
                "length" => Ok(Value::Number(arr.borrow().len() as f64)),
                "push" | "pop" | "map" | "filter" | "reduce" | "join" => Ok(Value::NativeMethod {
                    receiver: Box::new(obj.clone()),
                    name: prop.to_string(),
                }),
                _ => Err(TexforgeError::runtime(
                    format!("Unknown array property '{}'", prop),
                    Some(span),
                )),
            },
            Value::String(ref s) => match prop {
                "length" => Ok(Value::Number(s.chars().count() as f64)),
                "toUpperCase" | "toLowerCase" | "trim" | "includes" | "split" => {
                    Ok(Value::NativeMethod {
                        receiver: Box::new(obj.clone()),
                        name: prop.to_string(),
                    })
                }
                _ => Err(TexforgeError::runtime(
                    format!("Unknown string property '{}'", prop),
                    Some(span),
                )),
            },
            Value::Pixel(px) => match prop {
                "r" => Ok(Value::Number(px.r)),
                "g" => Ok(Value::Number(px.g)),
                "b" => Ok(Value::Number(px.b)),
                "a" => Ok(Value::Number(px.a)),
                "toGray" | "toRGB" | "toRGBA" | "lerp" => Ok(Value::NativeMethod {
                    receiver: Box::new(obj),
                    name: prop.to_string(),
                }),
                _ => Err(TexforgeError::runtime(
                    format!("Unknown Pixel property '{}'", prop),
                    Some(span),
                )),
            },
            Value::Gray(ref g) => match prop {
                "toRGB" | "toRGBA" | "invert" | "blur" | "levels" | "clamp" => {
                    Ok(Value::NativeMethod {
                        receiver: Box::new(Value::Gray(g.clone())),
                        name: prop.to_string(),
                    })
                }
                _ => Err(TexforgeError::runtime(
                    format!("Unknown Gray property '{}'", prop),
                    Some(span),
                )),
            },
            Value::RGB(ref c) => match prop {
                "r" => Ok(Value::Gray(Arc::new(GrayNode::ChannelOfRgb {
                    src: c.clone(),
                    channel: 0,
                }))),
                "g" => Ok(Value::Gray(Arc::new(GrayNode::ChannelOfRgb {
                    src: c.clone(),
                    channel: 1,
                }))),
                "b" => Ok(Value::Gray(Arc::new(GrayNode::ChannelOfRgb {
                    src: c.clone(),
                    channel: 2,
                }))),
                "toGray" | "toRGBA" | "invert" | "blur" | "levels" => Ok(Value::NativeMethod {
                    receiver: Box::new(Value::RGB(c.clone())),
                    name: prop.to_string(),
                }),
                _ => Err(TexforgeError::runtime(
                    format!("Unknown RGB property '{}'", prop),
                    Some(span),
                )),
            },
            Value::RGBA(ref c) => match prop {
                "r" => Ok(Value::Gray(Arc::new(GrayNode::ChannelOfRgba {
                    src: c.clone(),
                    channel: 0,
                }))),
                "g" => Ok(Value::Gray(Arc::new(GrayNode::ChannelOfRgba {
                    src: c.clone(),
                    channel: 1,
                }))),
                "b" => Ok(Value::Gray(Arc::new(GrayNode::ChannelOfRgba {
                    src: c.clone(),
                    channel: 2,
                }))),
                "a" => Ok(Value::Gray(Arc::new(GrayNode::ChannelOfRgba {
                    src: c.clone(),
                    channel: 3,
                }))),
                "toRGB" | "toGray" | "invert" | "blur" => Ok(Value::NativeMethod {
                    receiver: Box::new(Value::RGBA(c.clone())),
                    name: prop.to_string(),
                }),
                _ => Err(TexforgeError::runtime(
                    format!("Unknown RGBA property '{}'", prop),
                    Some(span),
                )),
            },
            Value::Material(ref mat) => match prop {
                "baseColor" => Ok(match &mat.base_color {
                    Some(MaterialColor::Rgb(r)) => Value::RGB(r.clone()),
                    Some(MaterialColor::Rgba(r)) => Value::RGBA(r.clone()),
                    Some(MaterialColor::Pixel(p)) => Value::Pixel(*p),
                    None => Value::Null,
                }),
                "normal" => Ok(mat
                    .normal
                    .as_ref()
                    .map(|n| Value::RGB(n.clone()))
                    .unwrap_or(Value::Null)),
                "roughness" => Ok(mat
                    .roughness
                    .as_ref()
                    .map(|g| Value::Gray(g.clone()))
                    .unwrap_or(Value::Null)),
                "metallic" => Ok(mat
                    .metallic
                    .as_ref()
                    .map(|g| Value::Gray(g.clone()))
                    .unwrap_or(Value::Null)),
                "height" => Ok(mat
                    .height
                    .as_ref()
                    .map(|g| Value::Gray(g.clone()))
                    .unwrap_or(Value::Null)),
                "ambientOcclusion" | "ao" => Ok(mat
                    .ambient_occlusion
                    .as_ref()
                    .map(|g| Value::Gray(g.clone()))
                    .unwrap_or(Value::Null)),
                "emissive" => Ok(match &mat.emissive {
                    Some(MaterialColor::Rgb(r)) => Value::RGB(r.clone()),
                    Some(MaterialColor::Rgba(r)) => Value::RGBA(r.clone()),
                    Some(MaterialColor::Pixel(p)) => Value::Pixel(*p),
                    None => Value::Null,
                }),
                "opacity" => Ok(mat
                    .opacity
                    .as_ref()
                    .map(|g| Value::Gray(g.clone()))
                    .unwrap_or(Value::Null)),
                "with" => Ok(Value::NativeMethod {
                    receiver: Box::new(Value::Material(mat.clone())),
                    name: "with".to_string(),
                }),
                other => {
                    if let Some((_, layer)) = mat.extra.iter().find(|(k, _)| k == other) {
                        Ok(match layer {
                            MaterialExtraLayer::Gray(g) => Value::Gray(g.clone()),
                            MaterialExtraLayer::Rgb(r) => Value::RGB(r.clone()),
                            MaterialExtraLayer::Rgba(r) => Value::RGBA(r.clone()),
                            MaterialExtraLayer::Pixel(p) => Value::Pixel(*p),
                        })
                    } else {
                        Ok(Value::Null)
                    }
                }
            },
            other => Err(TexforgeError::runtime(
                format!("Cannot access property '{}' on {:?}", prop, other),
                Some(span),
            )),
        }
    }

    fn call_native_method(
        &mut self,
        receiver: Value,
        name: &str,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, TexforgeError> {
        match receiver {
            Value::Array(arr) => match name {
                "push" => {
                    let mut b = arr.borrow_mut();
                    for a in args {
                        b.push(a);
                    }
                    Ok(Value::Number(b.len() as f64))
                }
                "pop" => Ok(arr.borrow_mut().pop().unwrap_or(Value::Null)),
                "map" => {
                    let f = args.into_iter().next().ok_or_else(|| {
                        TexforgeError::runtime("array.map requires callback", Some(span))
                    })?;
                    let items = arr.borrow().clone();
                    let mut out = Vec::with_capacity(items.len());
                    for (i, item) in items.into_iter().enumerate() {
                        out.push(self.call_value(
                            f.clone(),
                            vec![item, Value::Number(i as f64)],
                            span,
                        )?);
                    }
                    Ok(Value::Array(Rc::new(RefCell::new(out))))
                }
                "filter" => {
                    let f = args.into_iter().next().ok_or_else(|| {
                        TexforgeError::runtime("array.filter requires callback", Some(span))
                    })?;
                    let items = arr.borrow().clone();
                    let mut out = Vec::new();
                    for (i, item) in items.into_iter().enumerate() {
                        let keep = self.call_value(
                            f.clone(),
                            vec![item.clone(), Value::Number(i as f64)],
                            span,
                        )?;
                        if keep.is_truthy() {
                            out.push(item);
                        }
                    }
                    Ok(Value::Array(Rc::new(RefCell::new(out))))
                }
                "reduce" => {
                    let f = args.first().cloned().ok_or_else(|| {
                        TexforgeError::runtime("array.reduce requires callback", Some(span))
                    })?;
                    let mut acc = args.get(1).cloned().unwrap_or(Value::Null);
                    let items = arr.borrow().clone();
                    for item in items {
                        acc = self.call_value(f.clone(), vec![acc, item], span)?;
                    }
                    Ok(acc)
                }
                "join" => {
                    let sep = args
                        .first()
                        .map(|v| v.display_str())
                        .unwrap_or_else(|| ",".to_string());
                    let joined: Vec<String> =
                        arr.borrow().iter().map(|v| v.display_str()).collect();
                    Ok(Value::String(joined.join(&sep)))
                }
                _ => Err(TexforgeError::runtime(
                    format!("Unknown array method '{}'", name),
                    Some(span),
                )),
            },
            Value::String(s) => match name {
                "toUpperCase" => Ok(Value::String(s.to_uppercase())),
                "toLowerCase" => Ok(Value::String(s.to_lowercase())),
                "trim" => Ok(Value::String(s.trim().to_string())),
                "includes" => {
                    let needle = args
                        .first()
                        .map(|v| v.as_string())
                        .transpose()?
                        .unwrap_or_default();
                    Ok(Value::Bool(s.contains(&needle)))
                }
                "split" => {
                    let sep = args
                        .first()
                        .map(|v| v.as_string())
                        .transpose()?
                        .unwrap_or_default();
                    let parts: Vec<Value> = s
                        .split(&sep)
                        .map(|p| Value::String(p.to_string()))
                        .collect();
                    Ok(Value::Array(Rc::new(RefCell::new(parts))))
                }
                _ => Err(TexforgeError::runtime(
                    format!("Unknown string method '{}'", name),
                    Some(span),
                )),
            },
            Value::Pixel(px) => match name {
                "toGray" => Ok(Value::Number(px.luminance())),
                "toRGB" => Ok(Value::RGB(Arc::new(RgbNode::Uniform(px)))),
                "toRGBA" => Ok(Value::RGBA(Arc::new(RgbaNode::Uniform(px)))),
                "lerp" => {
                    let other = value_to_pixel(args.first().ok_or_else(|| {
                        TexforgeError::runtime("Pixel.lerp expects target pixel", Some(span))
                    })?)?;
                    let t = args
                        .get(1)
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(0.5);
                    Ok(Value::Pixel(px.lerp(other, t)))
                }
                _ => Err(TexforgeError::runtime(
                    format!("Unknown Pixel method '{}'", name),
                    Some(span),
                )),
            },
            Value::Gray(g) => match name {
                "toRGB" => Ok(Value::RGB(Arc::new(RgbNode::FromGray(g)))),
                "toRGBA" => {
                    let alpha = match args.first() {
                        Some(v) => value_to_gray(v)?,
                        None => Arc::new(GrayNode::Uniform(1.0)),
                    };
                    Ok(Value::RGBA(Arc::new(RgbaNode::FromGray { src: g, alpha })))
                }
                "invert" => Ok(Value::Gray(Arc::new(GrayNode::Unary {
                    op: TexUnaryOp::Invert,
                    src: g,
                }))),
                "blur" => {
                    let radius = args
                        .first()
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(2.0);
                    Ok(Value::Gray(Arc::new(GrayNode::Blur { src: g, radius })))
                }
                "levels" => {
                    let in_min = args
                        .first()
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(0.0);
                    let in_max = args
                        .get(1)
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(1.0);
                    let gamma = args
                        .get(2)
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(1.0);
                    Ok(Value::Gray(Arc::new(GrayNode::Levels {
                        src: g,
                        in_min,
                        in_max,
                        gamma,
                        out_min: 0.0,
                        out_max: 1.0,
                    })))
                }
                "clamp" => {
                    let min = args
                        .first()
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(0.0);
                    let max = args
                        .get(1)
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(1.0);
                    Ok(Value::Gray(Arc::new(GrayNode::Clamp { src: g, min, max })))
                }
                _ => Err(TexforgeError::runtime(
                    format!("Unknown Gray method '{}'", name),
                    Some(span),
                )),
            },
            Value::RGB(c) => match name {
                "toGray" => Ok(Value::Gray(Arc::new(GrayNode::RgbToGray(c)))),
                "toRGBA" => {
                    let alpha = match args.first() {
                        Some(v) => value_to_gray(v)?,
                        None => Arc::new(GrayNode::Uniform(1.0)),
                    };
                    Ok(Value::RGBA(Arc::new(RgbaNode::FromRgb { src: c, alpha })))
                }
                "invert" => Ok(Value::RGB(Arc::new(RgbNode::Unary {
                    op: TexUnaryOp::Invert,
                    src: c,
                }))),
                "blur" => {
                    let radius = args
                        .first()
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(2.0);
                    Ok(Value::RGB(Arc::new(RgbNode::Blur { src: c, radius })))
                }
                "levels" => {
                    let in_min = args
                        .first()
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(0.0);
                    let in_max = args
                        .get(1)
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(1.0);
                    let gamma = args
                        .get(2)
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(1.0);
                    Ok(Value::RGB(Arc::new(RgbNode::Levels {
                        src: c,
                        in_min,
                        in_max,
                        gamma,
                        out_min: 0.0,
                        out_max: 1.0,
                    })))
                }
                _ => Err(TexforgeError::runtime(
                    format!("Unknown RGB method '{}'", name),
                    Some(span),
                )),
            },
            Value::RGBA(c) => match name {
                "toRGB" => Ok(Value::RGB(Arc::new(RgbNode::FromRgba(c)))),
                "toGray" => Ok(Value::Gray(Arc::new(GrayNode::RgbaToGray(c)))),
                "invert" => Ok(Value::RGBA(Arc::new(RgbaNode::Unary {
                    op: TexUnaryOp::Invert,
                    src: c,
                }))),
                "blur" => {
                    let radius = args
                        .first()
                        .map(|v| v.as_number())
                        .transpose()?
                        .unwrap_or(2.0);
                    Ok(Value::RGBA(Arc::new(RgbaNode::Blur { src: c, radius })))
                }
                _ => Err(TexforgeError::runtime(
                    format!("Unknown RGBA method '{}'", name),
                    Some(span),
                )),
            },
            Value::Material(mat) => match name {
                "with" => {
                    let mut next = (*mat).clone();
                    if let Some(arg) = args.first() {
                        apply_material_layers(&mut next, arg)?;
                    }
                    Ok(Value::Material(Rc::new(next)))
                }
                _ => Err(TexforgeError::runtime(
                    format!("Unknown Material method '{}'", name),
                    Some(span),
                )),
            },
            _ => Err(TexforgeError::runtime(
                format!("No native method '{}'", name),
                Some(span),
            )),
        }
    }

    fn register_builtins(&mut self) {
        let reg =
            |name: &str, func: fn(&mut Interpreter, Vec<Value>) -> Result<Value, TexforgeError>| {
                self.env.borrow_mut().define(
                    name.to_string(),
                    Value::NativeFn {
                        name: name.to_string(),
                        func,
                    },
                    true,
                );
            };

        self.env
            .borrow_mut()
            .define("PI".into(), Value::Number(std::f64::consts::PI), true);
        self.env
            .borrow_mut()
            .define("TAU".into(), Value::Number(std::f64::consts::TAU), true);

        reg("print", |interp, args| {
            let line = args
                .iter()
                .map(|v| v.display_str())
                .collect::<Vec<_>>()
                .join(" ");
            if interp.capture_logs {
                interp.logs.push(line);
            } else {
                println!("{}", line);
            }
            Ok(Value::Null)
        });

        reg("range", |_, args| {
            let a = args
                .first()
                .map(|v| v.as_number())
                .transpose()?
                .unwrap_or(0.0);
            let (start, end) = if args.len() >= 2 {
                (a as i64, args[1].as_number()? as i64)
            } else {
                (0, a as i64)
            };
            let step = args
                .get(2)
                .map(|v| v.as_number())
                .transpose()?
                .unwrap_or(1.0) as i64;
            if step == 0 {
                return Err(TexforgeError::runtime("range() step cannot be 0", None));
            }
            let mut out = Vec::new();
            let mut i = start;
            if step > 0 {
                while i < end {
                    out.push(Value::Number(i as f64));
                    i += step;
                }
            } else {
                while i > end {
                    out.push(Value::Number(i as f64));
                    i += step;
                }
            }
            Ok(Value::Array(Rc::new(RefCell::new(out))))
        });

        // Math
        reg("sin", |_, a| Ok(Value::Number(arg_num(&a, 0)?.sin())));
        reg("cos", |_, a| Ok(Value::Number(arg_num(&a, 0)?.cos())));
        reg("tan", |_, a| Ok(Value::Number(arg_num(&a, 0)?.tan())));
        reg("asin", |_, a| Ok(Value::Number(arg_num(&a, 0)?.asin())));
        reg("acos", |_, a| Ok(Value::Number(arg_num(&a, 0)?.acos())));
        reg("atan", |_, a| Ok(Value::Number(arg_num(&a, 0)?.atan())));
        reg("atan2", |_, a| {
            Ok(Value::Number(arg_num(&a, 0)?.atan2(arg_num(&a, 1)?)))
        });
        reg("sqrt", |_, a| Ok(Value::Number(arg_num(&a, 0)?.sqrt())));
        reg("abs", |_, a| match a.first() {
            Some(Value::Gray(g)) => Ok(Value::Gray(Arc::new(GrayNode::Unary {
                op: TexUnaryOp::Abs,
                src: g.clone(),
            }))),
            Some(v) => Ok(Value::Number(v.as_number()?.abs())),
            None => Err(TexforgeError::runtime("abs expects 1 arg", None)),
        });
        reg("floor", |_, a| Ok(Value::Number(arg_num(&a, 0)?.floor())));
        reg("ceil", |_, a| Ok(Value::Number(arg_num(&a, 0)?.ceil())));
        reg("round", |_, a| Ok(Value::Number(arg_num(&a, 0)?.round())));
        reg("fract", |_, a| {
            Ok(Value::Number(arg_num(&a, 0)?.rem_euclid(1.0)))
        });
        reg("exp", |_, a| Ok(Value::Number(arg_num(&a, 0)?.exp())));
        reg("log", |_, a| Ok(Value::Number(arg_num(&a, 0)?.ln())));
        reg("min", |_, a| {
            Ok(Value::Number(arg_num(&a, 0)?.min(arg_num(&a, 1)?)))
        });
        reg("max", |_, a| {
            Ok(Value::Number(arg_num(&a, 0)?.max(arg_num(&a, 1)?)))
        });
        reg("pow", |_, a| {
            Ok(Value::Number(arg_num(&a, 0)?.powf(arg_num(&a, 1)?)))
        });
        reg("mod", |_, a| {
            Ok(Value::Number(arg_num(&a, 0)?.rem_euclid(arg_num(&a, 1)?)))
        });
        reg("step", |_, a| {
            let edge = arg_num(&a, 0)?;
            let x = arg_num(&a, 1)?;
            Ok(Value::Number(if x >= edge { 1.0 } else { 0.0 }))
        });
        reg("smoothstep", |_, a| {
            let e0 = arg_num(&a, 0)?;
            let e1 = arg_num(&a, 1)?;
            let x = a
                .get(2)
                .ok_or_else(|| TexforgeError::runtime("smoothstep expects 3 args", None))?;
            match x {
                Value::Number(n) => {
                    let t = ((*n - e0) / (e1 - e0).max(1e-6)).clamp(0.0, 1.0);
                    Ok(Value::Number(t * t * (3.0 - 2.0 * t)))
                }
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Smoothstep {
                    src: g.clone(),
                    edge0: e0,
                    edge1: e1,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("smoothstep invalid 3rd arg {:?}", other),
                    None,
                )),
            }
        });
        reg("clamp", |_, a| {
            let first = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("clamp expects value", None))?;
            let min = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(0.0);
            let max = a.get(2).map(|v| v.as_number()).transpose()?.unwrap_or(1.0);
            match first {
                Value::Number(n) => Ok(Value::Number(n.clamp(min, max))),
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Clamp {
                    src: g.clone(),
                    min,
                    max,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("clamp unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("lerp", |_, a| {
            if a.len() < 3 {
                return Err(TexforgeError::runtime(
                    "lerp(a, b, t) expects 3 arguments",
                    None,
                ));
            }
            let t = a[2].as_number()?;
            match (&a[0], &a[1]) {
                (Value::Number(x), Value::Number(y)) => Ok(Value::Number(x + (y - x) * t)),
                (Value::Pixel(p1), Value::Pixel(p2)) => Ok(Value::Pixel(p1.lerp(*p2, t))),
                _ => {
                    let mask = Arc::new(GrayNode::Uniform(t));
                    if matches!(a[0], Value::Gray(_)) && matches!(a[1], Value::Gray(_)) {
                        Ok(Value::Gray(Arc::new(GrayNode::Blend {
                            base: value_to_gray(&a[0])?,
                            top: value_to_gray(&a[1])?,
                            mask,
                            mode: BlendMode::Normal,
                        })))
                    } else {
                        Ok(Value::RGB(Arc::new(RgbNode::Blend {
                            base: value_to_rgb(&a[0])?,
                            top: value_to_rgb(&a[1])?,
                            mask,
                            mode: BlendMode::Normal,
                        })))
                    }
                }
            }
        });

        // Pixel & uniform colors
        reg("pixel", |_, a| {
            let r = arg_num(&a, 0)?;
            let g = arg_num(&a, 1)?;
            let b = arg_num(&a, 2)?;
            let alpha = a.get(3).map(|v| v.as_number()).transpose()?.unwrap_or(1.0);
            Ok(Value::Pixel(PixelValue::new(r, g, b, alpha)))
        });
        reg("rgb", |_, a| {
            Ok(Value::Pixel(PixelValue::rgb(
                arg_num(&a, 0)?,
                arg_num(&a, 1)?,
                arg_num(&a, 2)?,
            )))
        });
        reg("rgba", |_, a| {
            Ok(Value::Pixel(PixelValue::new(
                arg_num(&a, 0)?,
                arg_num(&a, 1)?,
                arg_num(&a, 2)?,
                arg_num(&a, 3)?,
            )))
        });
        reg("hex", |_, a| {
            let s = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("hex expects string", None))?
                .as_string()?;
            Ok(Value::Pixel(parse_hex_color(&s)?))
        });
        reg("gray", |_, a| {
            let v = arg_num(&a, 0)?;
            Ok(Value::Gray(Arc::new(GrayNode::Uniform(v))))
        });
        reg("uniformGray", |_, a| {
            let v = arg_num(&a, 0)?;
            Ok(Value::Gray(Arc::new(GrayNode::Uniform(v))))
        });
        reg("uniformRGB", |_, a| {
            let px = if a.len() == 1 {
                value_to_pixel(&a[0])?
            } else {
                PixelValue::rgb(arg_num(&a, 0)?, arg_num(&a, 1)?, arg_num(&a, 2)?)
            };
            Ok(Value::RGB(Arc::new(RgbNode::Uniform(px))))
        });
        reg("uniformRGBA", |_, a| {
            let px = if a.len() == 1 {
                value_to_pixel(&a[0])?
            } else {
                PixelValue::new(
                    arg_num(&a, 0)?,
                    arg_num(&a, 1)?,
                    arg_num(&a, 2)?,
                    a.get(3).map(|v| v.as_number()).transpose()?.unwrap_or(1.0),
                )
            };
            Ok(Value::RGBA(Arc::new(RgbaNode::Uniform(px))))
        });

        // Generators
        reg("perlin", |_, a| {
            let scale = a.first().map(|v| v.as_number()).transpose()?.unwrap_or(8.0);
            let octaves = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(4.0) as u32;
            let persistence = a.get(2).map(|v| v.as_number()).transpose()?.unwrap_or(0.5);
            let lacunarity = a.get(3).map(|v| v.as_number()).transpose()?.unwrap_or(2.0);
            let seed = a.get(4).map(|v| v.as_number()).transpose()?.unwrap_or(1.0) as u32;
            Ok(Value::Gray(Arc::new(GrayNode::Perlin {
                scale,
                octaves,
                persistence,
                lacunarity,
                seed,
            })))
        });
        reg("fbm", |_, a| {
            let scale = a.first().map(|v| v.as_number()).transpose()?.unwrap_or(4.0);
            let octaves = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(5.0) as u32;
            let persistence = a.get(2).map(|v| v.as_number()).transpose()?.unwrap_or(0.5);
            let lacunarity = a.get(3).map(|v| v.as_number()).transpose()?.unwrap_or(2.0);
            let seed = a.get(4).map(|v| v.as_number()).transpose()?.unwrap_or(42.0) as u32;
            Ok(Value::Gray(Arc::new(GrayNode::Perlin {
                scale,
                octaves,
                persistence,
                lacunarity,
                seed,
            })))
        });
        reg("voronoi", |_, a| {
            let scale = a.first().map(|v| v.as_number()).transpose()?.unwrap_or(6.0);
            let jitter = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(1.0);
            let mode_str = a
                .get(2)
                .map(|v| v.as_string())
                .transpose()?
                .unwrap_or_else(|| "f1".to_string());
            let seed = a.get(3).map(|v| v.as_number()).transpose()?.unwrap_or(7.0) as u32;
            Ok(Value::Gray(Arc::new(GrayNode::Voronoi {
                scale,
                jitter,
                mode: VoronoiMode::from_str(&mode_str)?,
                seed,
            })))
        });
        reg("brick", |_, a| {
            let cols = a.first().map(|v| v.as_number()).transpose()?.unwrap_or(4.0);
            let rows = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(8.0);
            let mortar_x = a.get(2).map(|v| v.as_number()).transpose()?.unwrap_or(0.06);
            let mortar_y = a.get(3).map(|v| v.as_number()).transpose()?.unwrap_or(0.08);
            let bevel = a.get(4).map(|v| v.as_number()).transpose()?.unwrap_or(0.05);
            let offset = a.get(5).map(|v| v.as_number()).transpose()?.unwrap_or(0.5);
            let seed = a.get(6).map(|v| v.as_number()).transpose()?.unwrap_or(13.0) as u32;
            Ok(Value::Gray(Arc::new(GrayNode::Brick {
                cols,
                rows,
                mortar_x,
                mortar_y,
                bevel,
                offset,
                seed,
            })))
        });
        reg("checker", |_, a| {
            let cols = a.first().map(|v| v.as_number()).transpose()?.unwrap_or(8.0);
            let rows = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(cols);
            Ok(Value::Gray(Arc::new(GrayNode::Checker { cols, rows })))
        });
        reg("gradientLinear", |_, a| {
            let angle_deg = a.first().map(|v| v.as_number()).transpose()?.unwrap_or(0.0);
            Ok(Value::Gray(Arc::new(GrayNode::GradientLinear {
                angle_deg,
            })))
        });
        reg("gradientRadial", |_, a| {
            let cx = a.first().map(|v| v.as_number()).transpose()?.unwrap_or(0.5);
            let cy = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(0.5);
            let radius = a.get(2).map(|v| v.as_number()).transpose()?.unwrap_or(0.5);
            Ok(Value::Gray(Arc::new(GrayNode::GradientRadial {
                cx,
                cy,
                radius,
            })))
        });
        reg("whiteNoise", |_, a| {
            let seed = a.first().map(|v| v.as_number()).transpose()?.unwrap_or(1.0) as u32;
            Ok(Value::Gray(Arc::new(GrayNode::WhiteNoise { seed })))
        });
        reg("shaderGray", |_, a| {
            let fn_val = match a.first() {
                Some(Value::Function(f)) => f.clone(),
                _ => {
                    return Err(TexforgeError::runtime(
                        "shaderGray expects a function",
                        None,
                    ));
                }
            };
            Ok(Value::Gray(Arc::new(GrayNode::Shader(Arc::new(
                ClosureGrayShader {
                    fn_val,
                    interpreter: RefCell::new(Interpreter::detached()),
                },
            )))))
        });
        // Pixel is the language's per-pixel grayscale primitive. Keep shaderGray
        // as a descriptive alias for existing programs.
        reg("Pixel", |_, a| {
            let fn_val = match a.first() {
                Some(Value::Function(f)) => f.clone(),
                _ => return Err(TexforgeError::runtime("Pixel expects a function", None)),
            };
            Ok(Value::Gray(Arc::new(GrayNode::Shader(Arc::new(
                ClosureGrayShader {
                    fn_val,
                    interpreter: RefCell::new(Interpreter::detached()),
                },
            )))))
        });
        reg("tileablePixel", |_, a| {
            let fn_val = match a.first() {
                Some(Value::Function(f)) => f.clone(),
                _ => {
                    return Err(TexforgeError::runtime(
                        "tileablePixel expects a function",
                        None,
                    ));
                }
            };
            Ok(Value::Gray(Arc::new(GrayNode::Shader(Arc::new(
                TileableGrayShader {
                    fn_val,
                    interpreter: RefCell::new(Interpreter::detached()),
                },
            )))))
        });
        reg("tileSampler", |_, a| {
            let pattern = match a.first() {
                Some(value) => value_to_gray(value)?,
                None => {
                    return Err(TexforgeError::runtime(
                        "tileSampler expects a Gray pattern",
                        None,
                    ));
                }
            };
            let columns = (arg_num(&a, 1)? as u32).max(1);
            let rows = (arg_num(&a, 2)? as u32).max(1);
            let seed = a.get(3).map(|v| v.as_number()).transpose()?.unwrap_or(1.0) as u32;
            let size_random = a.get(4).map(|v| v.as_number()).transpose()?.unwrap_or(0.35);
            let rotation_random = a.get(5).map(|v| v.as_number()).transpose()?.unwrap_or(1.0);
            let position_random = a.get(6).map(|v| v.as_number()).transpose()?.unwrap_or(0.2);
            let scale = a.get(7).map(|v| v.as_number()).transpose()?.unwrap_or(1.0);
            let value_min = a.get(8).map(|v| v.as_number()).transpose()?.unwrap_or(0.0);
            let value_max = a.get(9).map(|v| v.as_number()).transpose()?.unwrap_or(1.0);
            Ok(Value::Gray(Arc::new(GrayNode::TileSampler {
                pattern,
                columns,
                rows,
                seed,
                size_random,
                rotation_random,
                position_random,
                scale,
                value_min,
                value_max,
            })))
        });
        reg("shaderRGB", |_, a| {
            let fn_val = match a.first() {
                Some(Value::Function(f)) => f.clone(),
                _ => return Err(TexforgeError::runtime("shaderRGB expects a function", None)),
            };
            Ok(Value::RGB(Arc::new(RgbNode::Shader(Arc::new(
                ClosurePixelShader {
                    fn_val,
                    interpreter: RefCell::new(Interpreter::detached()),
                },
            )))))
        });
        reg("shaderRGBA", |_, a| {
            let fn_val = match a.first() {
                Some(Value::Function(f)) => f.clone(),
                _ => {
                    return Err(TexforgeError::runtime(
                        "shaderRGBA expects a function",
                        None,
                    ));
                }
            };
            Ok(Value::RGBA(Arc::new(RgbaNode::Shader(Arc::new(
                ClosurePixelShader {
                    fn_val,
                    interpreter: RefCell::new(Interpreter::detached()),
                },
            )))))
        });

        // Combiners & converters
        reg("combineRGB", |_, a| {
            if a.len() < 3 {
                return Err(TexforgeError::runtime(
                    "combineRGB(r, g, b) expects 3 args",
                    None,
                ));
            }
            Ok(Value::RGB(Arc::new(RgbNode::Combine {
                r: value_to_gray(&a[0])?,
                g: value_to_gray(&a[1])?,
                b: value_to_gray(&a[2])?,
            })))
        });
        reg("combineRGBA", |_, a| {
            if a.len() < 4 {
                return Err(TexforgeError::runtime(
                    "combineRGBA(r, g, b, a) expects 4 args",
                    None,
                ));
            }
            Ok(Value::RGBA(Arc::new(RgbaNode::Combine {
                r: value_to_gray(&a[0])?,
                g: value_to_gray(&a[1])?,
                b: value_to_gray(&a[2])?,
                a: value_to_gray(&a[3])?,
            })))
        });
        reg("toRGB", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("toRGB expects 1 arg", None))?;
            Ok(Value::RGB(value_to_rgb(v)?))
        });
        reg("toRGBA", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("toRGBA expects 1+ args", None))?;
            let alpha = match a.get(1) {
                Some(av) => value_to_gray(av)?,
                None => Arc::new(GrayNode::Uniform(1.0)),
            };
            match v {
                Value::RGBA(c) => Ok(Value::RGBA(c.clone())),
                Value::RGB(c) => Ok(Value::RGBA(Arc::new(RgbaNode::FromRgb {
                    src: c.clone(),
                    alpha,
                }))),
                Value::Gray(g) => Ok(Value::RGBA(Arc::new(RgbaNode::FromGray {
                    src: g.clone(),
                    alpha,
                }))),
                Value::Pixel(p) => Ok(Value::RGBA(Arc::new(RgbaNode::Uniform(*p)))),
                other => Err(TexforgeError::runtime(
                    format!("Cannot convert {:?} to RGBA", other),
                    None,
                )),
            }
        });
        reg("toGray", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("toGray expects 1 arg", None))?;
            Ok(Value::Gray(value_to_gray(v)?))
        });

        // Filters
        reg("invert", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("invert expects 1 arg", None))?;
            match v {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Unary {
                    op: TexUnaryOp::Invert,
                    src: g.clone(),
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::Unary {
                    op: TexUnaryOp::Invert,
                    src: c.clone(),
                }))),
                Value::RGBA(c) => Ok(Value::RGBA(Arc::new(RgbaNode::Unary {
                    op: TexUnaryOp::Invert,
                    src: c.clone(),
                }))),
                Value::Number(n) => Ok(Value::Number(1.0 - n)),
                other => Err(TexforgeError::runtime(
                    format!("invert unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("levels", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("levels expects input", None))?;
            let in_min = arg_num(&a, 1)?;
            let in_max = arg_num(&a, 2)?;
            let gamma = a.get(3).map(|x| x.as_number()).transpose()?.unwrap_or(1.0);
            let out_min = a.get(4).map(|x| x.as_number()).transpose()?.unwrap_or(0.0);
            let out_max = a.get(5).map(|x| x.as_number()).transpose()?.unwrap_or(1.0);
            match v {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Levels {
                    src: g.clone(),
                    in_min,
                    in_max,
                    gamma,
                    out_min,
                    out_max,
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::Levels {
                    src: c.clone(),
                    in_min,
                    in_max,
                    gamma,
                    out_min,
                    out_max,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("levels unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("histogramScan", |_, a| {
            let g = value_to_gray(
                a.first()
                    .ok_or_else(|| TexforgeError::runtime("histogramScan expects Gray", None))?,
            )?;
            let position = arg_num(&a, 1)?;
            let contrast = arg_num(&a, 2)?;
            Ok(Value::Gray(Arc::new(GrayNode::HistogramScan {
                src: g,
                position,
                contrast,
            })))
        });
        reg("histogramScanNonUniform", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("histogramScanNonUniform expects an input", None)
            })?)?;
            let position_map = value_to_gray(a.get(1).ok_or_else(|| {
                TexforgeError::runtime("histogramScanNonUniform expects a position map", None)
            })?)?;
            let contrast_map = value_to_gray(a.get(2).ok_or_else(|| {
                TexforgeError::runtime("histogramScanNonUniform expects a contrast map", None)
            })?)?;
            let position = a.get(3).map(Value::as_number).transpose()?.unwrap_or(0.5);
            let contrast = a.get(4).map(Value::as_number).transpose()?.unwrap_or(0.5);
            let position_influence = a.get(5).map(Value::as_number).transpose()?.unwrap_or(0.5);
            let contrast_influence = a.get(6).map(Value::as_number).transpose()?.unwrap_or(1.0);
            Ok(Value::Gray(Arc::new(GrayNode::HistogramScanNonUniform {
                src,
                position_map,
                contrast_map,
                position,
                contrast,
                position_influence,
                contrast_influence,
            })))
        });
        reg("autoLevels", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("autoLevels expects a grayscale input", None)
            })?)?;
            Ok(Value::Gray(Arc::new(GrayNode::AutoLevels { src })))
        });
        reg("contrast", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("contrast expects a grayscale input", None)
            })?)?;
            let factor = arg_num(&a, 1)?;
            let pivot = a.get(2).map(Value::as_number).transpose()?.unwrap_or(0.5);
            Ok(Value::Gray(Arc::new(GrayNode::Contrast {
                src,
                factor,
                pivot,
            })))
        });
        reg("quantize", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("quantize expects a grayscale input", None)
            })?)?;
            let levels = arg_num(&a, 1)?.round().max(2.0) as u32;
            Ok(Value::Gray(Arc::new(GrayNode::Quantize { src, levels })))
        });
        reg("threshold", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("threshold expects a grayscale input", None)
            })?)?;
            let threshold = arg_num(&a, 1)?;
            let mode = a
                .get(2)
                .map(Value::as_string)
                .transpose()?
                .unwrap_or_else(|| "greaterOrEqual".into());
            if ![
                "greater",
                "greaterOrEqual",
                "lower",
                "lowerOrEqual",
                ">",
                ">=",
                "<",
                "<=",
            ]
            .contains(&mode.as_str())
            {
                return Err(TexforgeError::runtime(
                    format!("Unknown threshold mode '{}'", mode),
                    None,
                ));
            }
            Ok(Value::Gray(Arc::new(GrayNode::Threshold {
                src,
                threshold,
                mode,
            })))
        });
        reg("histogramRange", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("histogramRange expects a grayscale input", None)
            })?)?;
            let range = arg_num(&a, 1)?;
            let position = a.get(2).map(Value::as_number).transpose()?.unwrap_or(0.5);
            Ok(Value::Gray(Arc::new(GrayNode::HistogramRange {
                src,
                range,
                position,
            })))
        });
        reg("histogramShift", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("histogramShift expects a grayscale input", None)
            })?)?;
            let shift = arg_num(&a, 1)?;
            Ok(Value::Gray(Arc::new(GrayNode::HistogramShift {
                src,
                shift,
            })))
        });
        reg("histogramSelect", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("histogramSelect expects a grayscale input", None)
            })?)?;
            let position = arg_num(&a, 1)?;
            let range = a.get(2).map(Value::as_number).transpose()?.unwrap_or(0.25);
            let contrast = a.get(3).map(Value::as_number).transpose()?.unwrap_or(0.5);
            Ok(Value::Gray(Arc::new(GrayNode::HistogramSelect {
                src,
                position,
                range,
                contrast,
            })))
        });
        reg("blur", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("blur expects input", None))?;
            let radius = arg_num(&a, 1)?;
            match v {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Blur {
                    src: g.clone(),
                    radius,
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::Blur {
                    src: c.clone(),
                    radius,
                }))),
                Value::RGBA(c) => Ok(Value::RGBA(Arc::new(RgbaNode::Blur {
                    src: c.clone(),
                    radius,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("blur unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("directionalBlur", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("directionalBlur expects input", None))?;
            let angle_deg = arg_num(&a, 1)?;
            let distance = arg_num(&a, 2)?;
            match v {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::DirectionalBlur {
                    src: g.clone(),
                    angle_deg,
                    distance,
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::DirectionalBlur {
                    src: c.clone(),
                    angle_deg,
                    distance,
                }))),
                Value::RGBA(c) => Ok(Value::RGBA(Arc::new(RgbaNode::DirectionalBlur {
                    src: c.clone(),
                    angle_deg,
                    distance,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("directionalBlur unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("warp", |_, a| {
            if a.len() < 3 {
                return Err(TexforgeError::runtime(
                    "warp(input, intensityMap, strength) expects 3 args",
                    None,
                ));
            }
            let intensity_map = value_to_gray(&a[1])?;
            let strength = a[2].as_number()?;
            match &a[0] {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Warp {
                    src: g.clone(),
                    intensity_map,
                    strength,
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::Warp {
                    src: c.clone(),
                    intensity_map,
                    strength,
                }))),
                Value::RGBA(c) => Ok(Value::RGBA(Arc::new(RgbaNode::Warp {
                    src: c.clone(),
                    intensity_map,
                    strength,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("warp unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("directionalWarp", |_, a| {
            if a.len() < 4 {
                return Err(TexforgeError::runtime(
                    "directionalWarp(input, intensityMap, angleDeg, strength) expects 4 args",
                    None,
                ));
            }
            let intensity_map = value_to_gray(&a[1])?;
            let angle_deg = a[2].as_number()?;
            let strength = a[3].as_number()?;
            match &a[0] {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::DirectionalWarp {
                    src: g.clone(),
                    intensity_map,
                    angle_deg,
                    strength,
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::DirectionalWarp {
                    src: c.clone(),
                    intensity_map,
                    angle_deg,
                    strength,
                }))),
                Value::RGBA(c) => Ok(Value::RGBA(Arc::new(RgbaNode::DirectionalWarp {
                    src: c.clone(),
                    intensity_map,
                    angle_deg,
                    strength,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("directionalWarp unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("vectorWarp", |_, a| {
            if a.len() < 3 {
                return Err(TexforgeError::runtime(
                    "vectorWarp(input, vectorMap, strength) expects 3 args",
                    None,
                ));
            }
            let vector_map = value_to_rgb(&a[1])?;
            let strength = a[2].as_number()?;
            match &a[0] {
                Value::Gray(src) => Ok(Value::Gray(Arc::new(GrayNode::VectorWarp {
                    src: src.clone(),
                    vector_map,
                    strength,
                }))),
                Value::RGB(src) => Ok(Value::RGB(Arc::new(RgbNode::VectorWarp {
                    src: src.clone(),
                    vector_map,
                    strength,
                }))),
                Value::RGBA(src) => Ok(Value::RGBA(Arc::new(RgbaNode::VectorWarp {
                    src: src.clone(),
                    vector_map,
                    strength,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("vectorWarp unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("floodFill", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("floodFill expects a grayscale mask", None)
            })?)?;
            let threshold = a.get(1).map(Value::as_number).transpose()?.unwrap_or(0.5);
            let wrap = match a.get(2) {
                Some(Value::Bool(v)) => *v,
                None => true,
                Some(_) => {
                    return Err(TexforgeError::runtime(
                        "floodFill wrap must be boolean",
                        None,
                    ));
                }
            };
            Ok(Value::Gray(Arc::new(GrayNode::FloodFill {
                src,
                threshold,
                wrap,
            })))
        });
        reg("floodFillToRandomGray", |_, a| {
            let labels = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("floodFillToRandomGray expects Flood Fill labels", None)
            })?)?;
            let seed = a.get(1).map(Value::as_number).transpose()?.unwrap_or(1.0) as u32;
            let min = a.get(2).map(Value::as_number).transpose()?.unwrap_or(0.0);
            let max = a.get(3).map(Value::as_number).transpose()?.unwrap_or(1.0);
            Ok(Value::Gray(Arc::new(GrayNode::FloodFillRandom {
                labels,
                seed,
                min,
                max,
            })))
        });
        reg("floodFillToRandomColor", |_, a| {
            let labels = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("floodFillToRandomColor expects Flood Fill labels", None)
            })?)?;
            let seed = a.get(1).map(Value::as_number).transpose()?.unwrap_or(1.0) as u32;
            Ok(Value::RGB(Arc::new(RgbNode::FloodFillRandomColor {
                labels,
                seed,
            })))
        });
        reg("floodFillToPosition", |_, a| {
            let labels = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("floodFillToPosition expects Flood Fill labels", None)
            })?)?;
            let axis = match a
                .get(1)
                .map(Value::as_string)
                .transpose()?
                .unwrap_or_else(|| "x".into())
                .to_lowercase()
                .as_str()
            {
                "x" | "u" => 0,
                "y" | "v" => 1,
                other => {
                    return Err(TexforgeError::runtime(
                        format!("Unknown flood fill position axis '{}'", other),
                        None,
                    ));
                }
            };
            Ok(Value::Gray(Arc::new(GrayNode::FloodFillPosition {
                labels,
                axis,
            })))
        });
        reg("floodFillToBBoxSize", |_, a| {
            let labels = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("floodFillToBBoxSize expects Flood Fill labels", None)
            })?)?;
            Ok(Value::Gray(Arc::new(GrayNode::FloodFillBBoxSize {
                labels,
            })))
        });
        reg("floodFillToGradient", |_, a| {
            let labels = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("floodFillToGradient expects Flood Fill labels", None)
            })?)?;
            let angle_deg = a.get(1).map(Value::as_number).transpose()?.unwrap_or(0.0);
            let angle_variation = a.get(2).map(Value::as_number).transpose()?.unwrap_or(0.0);
            let seed = a.get(3).map(Value::as_number).transpose()?.unwrap_or(1.0) as u32;
            Ok(Value::Gray(Arc::new(GrayNode::FloodFillGradient {
                labels,
                angle_deg,
                angle_variation,
                seed,
            })))
        });
        reg("distanceField", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("distanceField expects a grayscale mask", None)
            })?)?;
            let threshold = a.get(1).map(Value::as_number).transpose()?.unwrap_or(0.5);
            let wrap = match a.get(2) {
                Some(Value::Bool(v)) => *v,
                None => true,
                Some(_) => {
                    return Err(TexforgeError::runtime(
                        "distanceField wrap must be boolean",
                        None,
                    ));
                }
            };
            Ok(Value::Gray(Arc::new(GrayNode::DistanceField {
                src,
                threshold,
                wrap,
            })))
        });
        reg("bevelSmooth", |_, a| {
            let src = value_to_gray(a.first().ok_or_else(|| {
                TexforgeError::runtime("bevelSmooth expects a grayscale mask", None)
            })?)?;
            let distance = a.get(1).map(Value::as_number).transpose()?.unwrap_or(0.05);
            let direction = a
                .get(2)
                .map(Value::as_string)
                .transpose()?
                .unwrap_or_else(|| "in".into());
            let threshold = a.get(3).map(Value::as_number).transpose()?.unwrap_or(0.5);
            let smoothness = a.get(4).map(Value::as_number).transpose()?.unwrap_or(0.5);
            let wrap = match a.get(5) {
                Some(Value::Bool(v)) => *v,
                None => true,
                Some(_) => {
                    return Err(TexforgeError::runtime(
                        "bevelSmooth wrap must be boolean",
                        None,
                    ));
                }
            };
            Ok(Value::Gray(Arc::new(GrayNode::BevelSmooth {
                src,
                threshold,
                distance,
                direction,
                smoothness,
                wrap,
            })))
        });
        reg("slopeBlur", |_, a| {
            if a.len() < 2 {
                return Err(TexforgeError::runtime(
                    "slopeBlur(input, slopeMap, samples?, intensity?, mode?) expects 2+ args",
                    None,
                ));
            }
            let slope_map = value_to_gray(&a[1])?;
            let samples = a.get(2).map(|v| v.as_number()).transpose()?.unwrap_or(8.0) as u32;
            let intensity = a.get(3).map(|v| v.as_number()).transpose()?.unwrap_or(0.02);
            let mode_str = a
                .get(4)
                .map(|v| v.as_string())
                .transpose()?
                .unwrap_or_else(|| "blur".to_string());
            let mode = SlopeMode::from_str(&mode_str)?;
            match &a[0] {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::SlopeBlur {
                    src: g.clone(),
                    slope_map,
                    samples,
                    intensity,
                    mode,
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::SlopeBlur {
                    src: c.clone(),
                    slope_map,
                    samples,
                    intensity,
                    mode,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("slopeBlur unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("transform2D", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("transform2D expects input", None))?;
            let scale_x = a.get(1).map(|x| x.as_number()).transpose()?.unwrap_or(1.0);
            let scale_y = a
                .get(2)
                .map(|x| x.as_number())
                .transpose()?
                .unwrap_or(scale_x);
            let offset_x = a.get(3).map(|x| x.as_number()).transpose()?.unwrap_or(0.0);
            let offset_y = a.get(4).map(|x| x.as_number()).transpose()?.unwrap_or(0.0);
            let rotation_deg = a.get(5).map(|x| x.as_number()).transpose()?.unwrap_or(0.0);
            match v {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Transform2D {
                    src: g.clone(),
                    scale_x,
                    scale_y,
                    offset_x,
                    offset_y,
                    rotation_deg,
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::Transform2D {
                    src: c.clone(),
                    scale_x,
                    scale_y,
                    offset_x,
                    offset_y,
                    rotation_deg,
                }))),
                Value::RGBA(c) => Ok(Value::RGBA(Arc::new(RgbaNode::Transform2D {
                    src: c.clone(),
                    scale_x,
                    scale_y,
                    offset_x,
                    offset_y,
                    rotation_deg,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("transform2D unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("tile", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("tile expects input", None))?;
            let rx = arg_num(&a, 1)?;
            let ry = a.get(2).map(|x| x.as_number()).transpose()?.unwrap_or(rx);
            match v {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Transform2D {
                    src: g.clone(),
                    scale_x: rx,
                    scale_y: ry,
                    offset_x: 0.0,
                    offset_y: 0.0,
                    rotation_deg: 0.0,
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::Transform2D {
                    src: c.clone(),
                    scale_x: rx,
                    scale_y: ry,
                    offset_x: 0.0,
                    offset_y: 0.0,
                    rotation_deg: 0.0,
                }))),
                Value::RGBA(c) => Ok(Value::RGBA(Arc::new(RgbaNode::Transform2D {
                    src: c.clone(),
                    scale_x: rx,
                    scale_y: ry,
                    offset_x: 0.0,
                    offset_y: 0.0,
                    rotation_deg: 0.0,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("tile unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("normalFromHeight", |_, a| {
            let h =
                value_to_gray(a.first().ok_or_else(|| {
                    TexforgeError::runtime("normalFromHeight expects Gray", None)
                })?)?;
            let strength = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(2.0);
            Ok(Value::RGB(Arc::new(RgbNode::NormalFromHeight {
                height: h,
                strength,
            })))
        });
        reg("aoFromHeight", |_, a| {
            let h = value_to_gray(
                a.first()
                    .ok_or_else(|| TexforgeError::runtime("aoFromHeight expects Gray", None))?,
            )?;
            let radius = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(8.0);
            let intensity = a.get(2).map(|v| v.as_number()).transpose()?.unwrap_or(1.0);
            Ok(Value::Gray(Arc::new(GrayNode::AoFromHeight {
                height: h,
                radius,
                intensity,
            })))
        });
        reg("curvature", |_, a| {
            let h = value_to_gray(
                a.first()
                    .ok_or_else(|| TexforgeError::runtime("curvature expects Gray", None))?,
            )?;
            let intensity = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(1.0);
            Ok(Value::Gray(Arc::new(GrayNode::Curvature {
                height: h,
                intensity,
            })))
        });
        reg("edgeDetect", |_, a| {
            let g = value_to_gray(
                a.first()
                    .ok_or_else(|| TexforgeError::runtime("edgeDetect expects Gray", None))?,
            )?;
            let threshold = a.get(1).map(|v| v.as_number()).transpose()?.unwrap_or(0.1);
            Ok(Value::Gray(Arc::new(GrayNode::EdgeDetect {
                src: g,
                threshold,
            })))
        });
        reg("sharpen", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("sharpen expects input", None))?;
            let amount = a.get(1).map(|x| x.as_number()).transpose()?.unwrap_or(1.0);
            match v {
                Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Sharpen {
                    src: g.clone(),
                    amount,
                }))),
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::Sharpen {
                    src: c.clone(),
                    amount,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("sharpen unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("blend", |_, a| {
            if a.len() < 2 {
                return Err(TexforgeError::runtime(
                    "blend(base, top, opacityOrMask?, mode?) expects 2+ args",
                    None,
                ));
            }
            let mask = match a.get(2) {
                Some(v) => value_to_gray(v)?,
                None => Arc::new(GrayNode::Uniform(1.0)),
            };
            let mode_str = a
                .get(3)
                .map(|v| v.as_string())
                .transpose()?
                .unwrap_or_else(|| "normal".to_string());
            let mode = BlendMode::from_str(&mode_str)?;
            match (&a[0], &a[1]) {
                (Value::Gray(b), Value::Gray(t)) => Ok(Value::Gray(Arc::new(GrayNode::Blend {
                    base: b.clone(),
                    top: t.clone(),
                    mask,
                    mode,
                }))),
                (Value::RGBA(b), _) | (_, Value::RGBA(b)) => {
                    let _ = b;
                    Ok(Value::RGBA(Arc::new(RgbaNode::Blend {
                        base: value_to_rgba(&a[0])?,
                        top: value_to_rgba(&a[1])?,
                        mask,
                        mode,
                    })))
                }
                _ => Ok(Value::RGB(Arc::new(RgbNode::Blend {
                    base: value_to_rgb(&a[0])?,
                    top: value_to_rgb(&a[1])?,
                    mask,
                    mode,
                }))),
            }
        });
        reg("gradientMap", |_, a| {
            if a.len() < 2 {
                return Err(TexforgeError::runtime(
                    "gradientMap(gray, stops) expects 2 args",
                    None,
                ));
            }
            let src = value_to_gray(&a[0])?;
            let stops_arr = match &a[1] {
                Value::Array(arr) => arr.borrow().clone(),
                other => {
                    return Err(TexforgeError::runtime(
                        format!("gradientMap stops must be an array, got {:?}", other),
                        None,
                    ));
                }
            };
            let mut stops = Vec::with_capacity(stops_arr.len());
            for item in stops_arr {
                let tuple = match item {
                    Value::Array(t) => t.borrow().clone(),
                    _ => {
                        return Err(TexforgeError::runtime(
                            "Each gradientMap stop must be [position, Pixel]",
                            None,
                        ));
                    }
                };
                if tuple.len() < 2 {
                    return Err(TexforgeError::runtime(
                        "Each gradientMap stop must be [position, Pixel]",
                        None,
                    ));
                }
                stops.push((tuple[0].as_number()?, value_to_pixel(&tuple[1])?));
            }
            Ok(Value::RGBA(Arc::new(RgbaNode::GradientMap { src, stops })))
        });
        reg("hsl", |_, a| {
            let v = a
                .first()
                .ok_or_else(|| TexforgeError::runtime("hsl expects RGB/RGBA", None))?;
            let hue_shift = a.get(1).map(|x| x.as_number()).transpose()?.unwrap_or(0.0);
            let saturation = a.get(2).map(|x| x.as_number()).transpose()?.unwrap_or(1.0);
            let lightness = a.get(3).map(|x| x.as_number()).transpose()?.unwrap_or(0.0);
            match v {
                Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::Hsl {
                    src: c.clone(),
                    hue_shift,
                    saturation,
                    lightness,
                }))),
                Value::RGBA(c) => Ok(Value::RGBA(Arc::new(RgbaNode::Hsl {
                    src: c.clone(),
                    hue_shift,
                    saturation,
                    lightness,
                }))),
                other => Err(TexforgeError::runtime(
                    format!("hsl unsupported for {:?}", other),
                    None,
                )),
            }
        });
        reg("colorToMask", |_, a| {
            let src = value_to_rgb(a.first().ok_or_else(|| {
                TexforgeError::runtime("colorToMask expects an RGB input", None)
            })?)?;
            let target = value_to_rgb(a.get(1).ok_or_else(|| {
                TexforgeError::runtime("colorToMask expects a target color or map", None)
            })?)?;
            let threshold = a.get(2).map(Value::as_number).transpose()?.unwrap_or(0.08);
            let fade = a.get(3).map(Value::as_number).transpose()?.unwrap_or(0.04);
            Ok(Value::Gray(Arc::new(GrayNode::ColorToMask {
                src,
                target,
                threshold,
                fade,
            })))
        });
        reg("channelMixer", |_, a| {
            let src = value_to_rgb(a.first().ok_or_else(|| {
                TexforgeError::runtime("channelMixer expects an RGB input", None)
            })?)?;
            let red = parse_channel_weights(a.get(1), [1.0, 0.0, 0.0])?;
            let green = parse_channel_weights(a.get(2), [0.0, 1.0, 0.0])?;
            let blue = parse_channel_weights(a.get(3), [0.0, 0.0, 1.0])?;
            let monochrome = match a.get(4) {
                Some(Value::Bool(value)) => *value,
                None => false,
                Some(_) => {
                    return Err(TexforgeError::runtime(
                        "channelMixer monochrome must be boolean",
                        None,
                    ));
                }
            };
            Ok(Value::RGB(Arc::new(RgbNode::ChannelMixer {
                src,
                red,
                green,
                blue,
                monochrome,
            })))
        });
        reg("quantizeColor", |_, a| {
            let src = value_to_rgb(a.first().ok_or_else(|| {
                TexforgeError::runtime("quantizeColor expects an RGB input", None)
            })?)?;
            let steps = |index: usize| -> Result<usize, TexforgeError> {
                let value = a
                    .get(index)
                    .map(Value::as_number)
                    .transpose()?
                    .unwrap_or(8.0);
                Ok(value.floor().max(2.0) as usize)
            };
            Ok(Value::RGB(Arc::new(RgbNode::QuantizeColor {
                src,
                red_steps: steps(1)?,
                green_steps: steps(2)?,
                blue_steps: steps(3)?,
            })))
        });

        // Material constructor (all layers optional)
        let mat_ctor: fn(&mut Interpreter, Vec<Value>) -> Result<Value, TexforgeError> = |_, a| {
            let mut mat = MaterialValue::default();
            if let Some(arg) = a.first() {
                if !matches!(arg, Value::Null) {
                    apply_material_layers(&mut mat, arg)?;
                }
            }
            Ok(Value::Material(Rc::new(mat)))
        };
        reg("material", mat_ctor);
        reg("Material", mat_ctor);

        // output(target, optionsOrName, size?)
        reg("output", |interp, a| {
            if a.len() < 2 {
                return Err(TexforgeError::runtime(
                    "output(target, optionsOrName, size?) expects at least 2 arguments",
                    None,
                ));
            }
            let target = &a[0];
            let (name, mut width, mut height, out_dir) = match &a[1] {
                Value::String(s) => (
                    s.clone(),
                    512usize,
                    512usize,
                    interp.default_out_dir.clone(),
                ),
                Value::Object(map) => {
                    let b = map.borrow();
                    let name = b
                        .get("name")
                        .ok_or_else(|| {
                            TexforgeError::runtime("output options requires 'name'", None)
                        })?
                        .as_string()?;
                    let (w, h) = match b.get("size") {
                        Some(sz) => parse_size(sz)?,
                        None => (512, 512),
                    };
                    let dir = match b.get("outDir") {
                        Some(d) => PathBuf::from(d.as_string()?),
                        None => interp.default_out_dir.clone(),
                    };
                    (name, w, h, dir)
                }
                other => {
                    return Err(TexforgeError::runtime(
                        format!(
                            "output 2nd arg must be string or options object, got {:?}",
                            other
                        ),
                        None,
                    ));
                }
            };
            if let Some(sz) = a.get(2) {
                let (w, h) = parse_size(sz)?;
                width = w;
                height = h;
            }
            interp.execute_output(target, &name, width, height, &out_dir)?;
            Ok(Value::Null)
        });
    }

    fn execute_output(
        &mut self,
        target: &Value,
        name: &str,
        width: usize,
        height: usize,
        out_dir: &Path,
    ) -> Result<(), TexforgeError> {
        let mut ctx = EvalContext::new(width, height);
        match target {
            Value::Gray(g) => {
                let buf = ctx.eval_gray(g)?;
                let path = out_dir.join(format!("{}.png", name));
                write_gray_png(&path, &buf)?;
                self.exported_files.push(path);
            }
            Value::RGB(c) => {
                let buf = ctx.eval_rgb(c)?;
                let path = out_dir.join(format!("{}.png", name));
                write_rgb_png(&path, &buf)?;
                self.exported_files.push(path);
            }
            Value::RGBA(c) => {
                let buf = ctx.eval_rgba(c)?;
                let path = out_dir.join(format!("{}.png", name));
                write_rgba_png(&path, &buf)?;
                self.exported_files.push(path);
            }
            Value::Pixel(px) => {
                let tex = Arc::new(RgbaNode::Uniform(*px));
                let buf = ctx.eval_rgba(&tex)?;
                let path = out_dir.join(format!("{}.png", name));
                write_rgba_png(&path, &buf)?;
                self.exported_files.push(path);
            }
            Value::Material(mat) => {
                let mat_dir = out_dir.join(name);
                fs::create_dir_all(&mat_dir).map_err(|e| {
                    TexforgeError::runtime(
                        format!(
                            "Failed to create material folder '{}': {}",
                            mat_dir.display(),
                            e
                        ),
                        None,
                    )
                })?;
                if let Some(bc) = &mat.base_color {
                    let path = mat_dir.join("baseColor.png");
                    self.write_material_color(&mut ctx, bc, &path)?;
                }
                if let Some(n) = &mat.normal {
                    let path = mat_dir.join("normal.png");
                    let buf = ctx.eval_rgb(n)?;
                    write_rgb_png(&path, &buf)?;
                    self.exported_files.push(path);
                }
                if let Some(r) = &mat.roughness {
                    let path = mat_dir.join("roughness.png");
                    let buf = ctx.eval_gray(r)?;
                    write_gray_png(&path, &buf)?;
                    self.exported_files.push(path);
                }
                if let Some(m) = &mat.metallic {
                    let path = mat_dir.join("metallic.png");
                    let buf = ctx.eval_gray(m)?;
                    write_gray_png(&path, &buf)?;
                    self.exported_files.push(path);
                }
                if let Some(h) = &mat.height {
                    let path = mat_dir.join("height.png");
                    let buf = ctx.eval_gray(h)?;
                    write_gray_png(&path, &buf)?;
                    self.exported_files.push(path);
                }
                if let Some(ao) = &mat.ambient_occlusion {
                    let path = mat_dir.join("ambientOcclusion.png");
                    let buf = ctx.eval_gray(ao)?;
                    write_gray_png(&path, &buf)?;
                    self.exported_files.push(path);
                }
                if let Some(em) = &mat.emissive {
                    let path = mat_dir.join("emissive.png");
                    self.write_material_color(&mut ctx, em, &path)?;
                }
                if let Some(op) = &mat.opacity {
                    let path = mat_dir.join("opacity.png");
                    let buf = ctx.eval_gray(op)?;
                    write_gray_png(&path, &buf)?;
                    self.exported_files.push(path);
                }
                for (layer_name, layer) in &mat.extra {
                    let path = mat_dir.join(format!("{}.png", layer_name));
                    match layer {
                        MaterialExtraLayer::Gray(g) => {
                            let buf = ctx.eval_gray(g)?;
                            write_gray_png(&path, &buf)?;
                        }
                        MaterialExtraLayer::Rgb(c) => {
                            let buf = ctx.eval_rgb(c)?;
                            write_rgb_png(&path, &buf)?;
                        }
                        MaterialExtraLayer::Rgba(c) => {
                            let buf = ctx.eval_rgba(c)?;
                            write_rgba_png(&path, &buf)?;
                        }
                        MaterialExtraLayer::Pixel(px) => {
                            let tex = Arc::new(RgbaNode::Uniform(*px));
                            let buf = ctx.eval_rgba(&tex)?;
                            write_rgba_png(&path, &buf)?;
                        }
                    }
                    self.exported_files.push(path);
                }
            }
            Value::Object(map) => {
                // Allow plain object literal typed/used directly as Material in output()
                let mut mat = MaterialValue::default();
                apply_material_layers(&mut mat, &Value::Object(map.clone()))?;
                return self.execute_output(
                    &Value::Material(Rc::new(mat)),
                    name,
                    width,
                    height,
                    out_dir,
                );
            }
            other => {
                return Err(TexforgeError::runtime(
                    format!(
                        "output() expects Material, RGBA, RGB, Gray, or Pixel; got {:?}",
                        other
                    ),
                    None,
                ));
            }
        }
        Ok(())
    }

    fn write_material_color(
        &mut self,
        ctx: &mut EvalContext,
        mc: &MaterialColor,
        path: &Path,
    ) -> Result<(), TexforgeError> {
        match mc {
            MaterialColor::Rgb(c) => {
                let buf = ctx.eval_rgb(c)?;
                write_rgb_png(path, &buf)?;
            }
            MaterialColor::Rgba(c) => {
                let buf = ctx.eval_rgba(c)?;
                write_rgba_png(path, &buf)?;
            }
            MaterialColor::Pixel(px) => {
                if (px.a - 1.0).abs() < 1e-6 {
                    let tex = Arc::new(RgbNode::Uniform(*px));
                    let buf = ctx.eval_rgb(&tex)?;
                    write_rgb_png(path, &buf)?;
                } else {
                    let tex = Arc::new(RgbaNode::Uniform(*px));
                    let buf = ctx.eval_rgba(&tex)?;
                    write_rgba_png(path, &buf)?;
                }
            }
        }
        self.exported_files.push(path.to_path_buf());
        Ok(())
    }
}

// ---- Runtime Helper Conversions & Operators ----

fn arg_num(args: &[Value], idx: usize) -> Result<f64, TexforgeError> {
    args.get(idx)
        .ok_or_else(|| TexforgeError::runtime(format!("Missing argument {}", idx), None))?
        .as_number()
}

fn parse_size(v: &Value) -> Result<(usize, usize), TexforgeError> {
    match v {
        Value::Number(n) => {
            let s = (*n as usize).max(1);
            Ok((s, s))
        }
        Value::Array(arr) => {
            let b = arr.borrow();
            if b.len() != 2 {
                return Err(TexforgeError::runtime(
                    "size tuple must be [width, height]",
                    None,
                ));
            }
            let w = (b[0].as_number()? as usize).max(1);
            let h = (b[1].as_number()? as usize).max(1);
            Ok((w, h))
        }
        other => Err(TexforgeError::runtime(
            format!("size must be number or [width, height], got {:?}", other),
            None,
        )),
    }
}

fn parse_hex_color(code: &str) -> Result<PixelValue, TexforgeError> {
    let s = code.trim().strip_prefix('#').unwrap_or(code.trim());
    let parse_byte = |slice: &str| -> Result<f64, TexforgeError> {
        let v = u8::from_str_radix(slice, 16)
            .map_err(|_| TexforgeError::runtime(format!("Invalid hex color '{}'", code), None))?;
        Ok(v as f64 / 255.0)
    };
    match s.len() {
        6 => Ok(PixelValue::rgb(
            parse_byte(&s[0..2])?,
            parse_byte(&s[2..4])?,
            parse_byte(&s[4..6])?,
        )),
        8 => Ok(PixelValue::new(
            parse_byte(&s[0..2])?,
            parse_byte(&s[2..4])?,
            parse_byte(&s[4..6])?,
            parse_byte(&s[6..8])?,
        )),
        _ => Err(TexforgeError::runtime(
            format!("Hex color '{}' must be #RRGGBB or #RRGGBBAA", code),
            None,
        )),
    }
}

fn value_to_pixel(v: &Value) -> Result<PixelValue, TexforgeError> {
    match v {
        Value::Pixel(p) => Ok(*p),
        Value::Number(n) => Ok(PixelValue::gray(*n)),
        Value::String(s) => parse_hex_color(s),
        other => Err(TexforgeError::runtime(
            format!("Expected Pixel, got {:?}", other),
            None,
        )),
    }
}

fn value_to_gray(v: &Value) -> Result<GrayTex, TexforgeError> {
    match v {
        Value::Gray(g) => Ok(g.clone()),
        Value::Number(n) => Ok(Arc::new(GrayNode::Uniform(*n))),
        Value::Pixel(p) => Ok(Arc::new(GrayNode::Uniform(p.luminance()))),
        Value::RGB(c) => Ok(Arc::new(GrayNode::RgbToGray(c.clone()))),
        Value::RGBA(c) => Ok(Arc::new(GrayNode::RgbaToGray(c.clone()))),
        other => Err(TexforgeError::runtime(
            format!("Expected Gray texture or number, got {:?}", other),
            None,
        )),
    }
}

fn value_to_rgb(v: &Value) -> Result<RgbTex, TexforgeError> {
    match v {
        Value::RGB(c) => Ok(c.clone()),
        Value::RGBA(c) => Ok(Arc::new(RgbNode::FromRgba(c.clone()))),
        Value::Gray(g) => Ok(Arc::new(RgbNode::FromGray(g.clone()))),
        Value::Pixel(p) => Ok(Arc::new(RgbNode::Uniform(*p))),
        Value::Number(n) => Ok(Arc::new(RgbNode::Uniform(PixelValue::gray(*n)))),
        other => Err(TexforgeError::runtime(
            format!("Expected RGB texture, got {:?}", other),
            None,
        )),
    }
}

fn parse_channel_weights(
    value: Option<&Value>,
    defaults: [f64; 3],
) -> Result<[f64; 3], TexforgeError> {
    let Some(value) = value else {
        return Ok(defaults);
    };
    let weights = match value {
        Value::Array(items) => items.borrow().clone(),
        other => {
            return Err(TexforgeError::runtime(
                format!(
                    "Channel mixer weights must be a 3-number array, got {:?}",
                    other
                ),
                None,
            ));
        }
    };
    if weights.len() != 3 {
        return Err(TexforgeError::runtime(
            "Channel mixer weights must contain exactly 3 numbers",
            None,
        ));
    }
    Ok([
        weights[0].as_number()?,
        weights[1].as_number()?,
        weights[2].as_number()?,
    ])
}

fn value_to_rgba(v: &Value) -> Result<RgbaTex, TexforgeError> {
    match v {
        Value::RGBA(c) => Ok(c.clone()),
        Value::RGB(c) => Ok(Arc::new(RgbaNode::FromRgb {
            src: c.clone(),
            alpha: Arc::new(GrayNode::Uniform(1.0)),
        })),
        Value::Gray(g) => Ok(Arc::new(RgbaNode::FromGray {
            src: g.clone(),
            alpha: Arc::new(GrayNode::Uniform(1.0)),
        })),
        Value::Pixel(p) => Ok(Arc::new(RgbaNode::Uniform(*p))),
        Value::Number(n) => Ok(Arc::new(RgbaNode::Uniform(PixelValue::gray(*n)))),
        other => Err(TexforgeError::runtime(
            format!("Expected RGBA texture, got {:?}", other),
            None,
        )),
    }
}

fn value_to_material_color(v: &Value) -> Result<MaterialColor, TexforgeError> {
    match v {
        Value::RGB(c) => Ok(MaterialColor::Rgb(c.clone())),
        Value::RGBA(c) => Ok(MaterialColor::Rgba(c.clone())),
        Value::Pixel(p) => Ok(MaterialColor::Pixel(*p)),
        Value::Gray(g) => Ok(MaterialColor::Rgb(Arc::new(RgbNode::FromGray(g.clone())))),
        Value::String(s) => Ok(MaterialColor::Pixel(parse_hex_color(s)?)),
        other => Err(TexforgeError::runtime(
            format!(
                "Expected RGB, RGBA, or Pixel for color layer, got {:?}",
                other
            ),
            None,
        )),
    }
}

fn apply_material_layers(mat: &mut MaterialValue, val: &Value) -> Result<(), TexforgeError> {
    let Value::Object(map) = val else {
        return Err(TexforgeError::runtime(
            "Material layers must be passed as an object",
            None,
        ));
    };
    for (k, v) in map.borrow().iter() {
        if matches!(v, Value::Null) {
            continue;
        }
        match k.as_str() {
            "baseColor" => mat.base_color = Some(value_to_material_color(v)?),
            "normal" => mat.normal = Some(value_to_rgb(v)?),
            "roughness" => mat.roughness = Some(value_to_gray(v)?),
            "metallic" => mat.metallic = Some(value_to_gray(v)?),
            "height" => mat.height = Some(value_to_gray(v)?),
            "ambientOcclusion" | "ao" => mat.ambient_occlusion = Some(value_to_gray(v)?),
            "emissive" => mat.emissive = Some(value_to_material_color(v)?),
            "opacity" => mat.opacity = Some(value_to_gray(v)?),
            "extra" => {
                if let Value::Object(extra_map) = v {
                    for (ek, ev) in extra_map.borrow().iter() {
                        if matches!(ev, Value::Null) {
                            continue;
                        }
                        let layer = match ev {
                            Value::Gray(g) => MaterialExtraLayer::Gray(g.clone()),
                            Value::RGB(c) => MaterialExtraLayer::Rgb(c.clone()),
                            Value::RGBA(c) => MaterialExtraLayer::Rgba(c.clone()),
                            Value::Pixel(p) => MaterialExtraLayer::Pixel(*p),
                            Value::Number(n) => {
                                MaterialExtraLayer::Gray(Arc::new(GrayNode::Uniform(*n)))
                            }
                            other => {
                                return Err(TexforgeError::runtime(
                                    format!("Invalid extra material layer '{}': {:?}", ek, other),
                                    None,
                                ));
                            }
                        };
                        mat.extra.push((ek.clone(), layer));
                    }
                }
            }
            other => {
                return Err(TexforgeError::runtime(
                    format!("Unknown Material layer '{}'", other),
                    None,
                ));
            }
        }
    }
    Ok(())
}

fn eval_unary_neg(val: Value, span: Span) -> Result<Value, TexforgeError> {
    match val {
        Value::Number(n) => Ok(Value::Number(-n)),
        Value::Pixel(p) => Ok(Value::Pixel(PixelValue::new(-p.r, -p.g, -p.b, p.a))),
        Value::Gray(g) => Ok(Value::Gray(Arc::new(GrayNode::Unary {
            op: TexUnaryOp::Neg,
            src: g,
        }))),
        Value::RGB(c) => Ok(Value::RGB(Arc::new(RgbNode::Unary {
            op: TexUnaryOp::Neg,
            src: c,
        }))),
        Value::RGBA(c) => Ok(Value::RGBA(Arc::new(RgbaNode::Unary {
            op: TexUnaryOp::Neg,
            src: c,
        }))),
        other => Err(TexforgeError::runtime(
            format!("Cannot negate {:?}", other),
            Some(span),
        )),
    }
}

fn apply_assign_op(
    op: AssignOp,
    lhs: Value,
    rhs: Value,
    span: Span,
) -> Result<Value, TexforgeError> {
    let bin = match op {
        AssignOp::AddAssign => BinaryOp::Add,
        AssignOp::SubAssign => BinaryOp::Sub,
        AssignOp::MulAssign => BinaryOp::Mul,
        AssignOp::DivAssign => BinaryOp::Div,
        AssignOp::Assign => unreachable!(),
    };
    eval_binary(bin, lhs, rhs, span)
}

fn eval_binary(op: BinaryOp, l: Value, r: Value, span: Span) -> Result<Value, TexforgeError> {
    match op {
        BinaryOp::Eq => return Ok(Value::Bool(values_equal(&l, &r))),
        BinaryOp::Ne => return Ok(Value::Bool(!values_equal(&l, &r))),
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            return match (&l, &r) {
                (Value::Number(a), Value::Number(b)) => Ok(Value::Bool(match op {
                    BinaryOp::Lt => a < b,
                    BinaryOp::Le => a <= b,
                    BinaryOp::Gt => a > b,
                    BinaryOp::Ge => a >= b,
                    _ => unreachable!(),
                })),
                (Value::String(a), Value::String(b)) => Ok(Value::Bool(match op {
                    BinaryOp::Lt => a < b,
                    BinaryOp::Le => a <= b,
                    BinaryOp::Gt => a > b,
                    BinaryOp::Ge => a >= b,
                    _ => unreachable!(),
                })),
                _ => Err(TexforgeError::runtime(
                    format!("Cannot compare {:?} and {:?}", l, r),
                    Some(span),
                )),
            };
        }
        BinaryOp::Add => {
            if matches!(l, Value::String(_)) || matches!(r, Value::String(_)) {
                return Ok(Value::String(format!(
                    "{}{}",
                    l.display_str(),
                    r.display_str()
                )));
            }
        }
        _ => {}
    }

    let tex_op = match op {
        BinaryOp::Add => TexBinaryOp::Add,
        BinaryOp::Sub => TexBinaryOp::Sub,
        BinaryOp::Mul => TexBinaryOp::Mul,
        BinaryOp::Div => TexBinaryOp::Div,
        BinaryOp::Mod => TexBinaryOp::Mod,
        _ => unreachable!(),
    };

    match (l, r) {
        (Value::Number(a), Value::Number(b)) => Ok(Value::Number(match op {
            BinaryOp::Add => a + b,
            BinaryOp::Sub => a - b,
            BinaryOp::Mul => a * b,
            BinaryOp::Div => a / b,
            BinaryOp::Mod => a.rem_euclid(b),
            _ => unreachable!(),
        })),
        (Value::Pixel(a), Value::Pixel(b)) => Ok(Value::Pixel(match op {
            BinaryOp::Add => PixelValue::new(a.r + b.r, a.g + b.g, a.b + b.b, (a.a + b.a) * 0.5),
            BinaryOp::Sub => PixelValue::new(a.r - b.r, a.g - b.g, a.b - b.b, a.a),
            BinaryOp::Mul => PixelValue::new(a.r * b.r, a.g * b.g, a.b * b.b, a.a * b.a),
            BinaryOp::Div => PixelValue::new(a.r / b.r, a.g / b.g, a.b / b.b, a.a),
            _ => {
                return Err(TexforgeError::runtime(
                    "Unsupported Pixel operator",
                    Some(span),
                ));
            }
        })),
        (Value::Pixel(a), Value::Number(s)) => Ok(Value::Pixel(match op {
            BinaryOp::Add => PixelValue::new(a.r + s, a.g + s, a.b + s, a.a),
            BinaryOp::Sub => PixelValue::new(a.r - s, a.g - s, a.b - s, a.a),
            BinaryOp::Mul => PixelValue::new(a.r * s, a.g * s, a.b * s, a.a),
            BinaryOp::Div => PixelValue::new(a.r / s, a.g / s, a.b / s, a.a),
            _ => {
                return Err(TexforgeError::runtime(
                    "Unsupported Pixel operator",
                    Some(span),
                ));
            }
        })),
        (Value::Number(s), Value::Pixel(a)) => Ok(Value::Pixel(match op {
            BinaryOp::Add => PixelValue::new(s + a.r, s + a.g, s + a.b, a.a),
            BinaryOp::Sub => PixelValue::new(s - a.r, s - a.g, s - a.b, a.a),
            BinaryOp::Mul => PixelValue::new(s * a.r, s * a.g, s * a.b, a.a),
            BinaryOp::Div => PixelValue::new(s / a.r, s / a.g, s / a.b, a.a),
            _ => {
                return Err(TexforgeError::runtime(
                    "Unsupported Pixel operator",
                    Some(span),
                ));
            }
        })),
        (a @ (Value::RGBA(_) | _), b @ Value::RGBA(_)) | (a @ Value::RGBA(_), b)
            if is_tex_or_scalar(&a) && is_tex_or_scalar(&b) =>
        {
            Ok(Value::RGBA(Arc::new(RgbaNode::Binary {
                op: tex_op,
                left: value_to_rgba(&a)?,
                right: value_to_rgba(&b)?,
            })))
        }
        (a @ (Value::RGB(_) | _), b @ Value::RGB(_)) | (a @ Value::RGB(_), b)
            if is_tex_or_scalar(&a) && is_tex_or_scalar(&b) =>
        {
            Ok(Value::RGB(Arc::new(RgbNode::Binary {
                op: tex_op,
                left: value_to_rgb(&a)?,
                right: value_to_rgb(&b)?,
            })))
        }
        (a @ (Value::Gray(_) | Value::Number(_)), b @ (Value::Gray(_) | Value::Number(_))) => {
            Ok(Value::Gray(Arc::new(GrayNode::Binary {
                op: tex_op,
                left: value_to_gray(&a)?,
                right: value_to_gray(&b)?,
            })))
        }
        (a, b) => Err(TexforgeError::runtime(
            format!("Unsupported operands {:?} and {:?}", a, b),
            Some(span),
        )),
    }
}

fn is_tex_or_scalar(v: &Value) -> bool {
    matches!(
        v,
        Value::Gray(_) | Value::RGB(_) | Value::RGBA(_) | Value::Pixel(_) | Value::Number(_)
    )
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => (x - y).abs() < 1e-12,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Null, Value::Null) => true,
        (Value::Pixel(x), Value::Pixel(y)) => x == y,
        _ => false,
    }
}
