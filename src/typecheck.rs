use std::collections::HashMap;

use crate::ast::*;
use crate::module::*;
use crate::span::{Span, TexforgeError};

#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Any,
    Number,
    String,
    Bool,
    Null,
    Void,
    Pixel,
    Gray,
    RGB,
    RGBA,
    Material,
    Array(Box<Ty>),
    Tuple(Vec<Ty>),
    Object(Vec<ObjFieldTy>),
    Union(Vec<Ty>),
    Function {
        params: Vec<FnParamTy>,
        ret: Box<Ty>,
    },
    TypeParam(String),
    Class(String, Vec<Ty>),
    ClassCtor(String),
    Interface(String, Vec<Ty>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjFieldTy {
    pub name: String,
    pub optional: bool,
    pub ty: Ty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnParamTy {
    pub name: String,
    pub optional: bool,
    pub ty: Ty,
}

#[derive(Debug, Clone)]
pub struct FieldInfo {
    pub ty: Ty,
    pub visibility: Visibility,
    pub is_static: bool,
    pub is_readonly: bool,
}

#[derive(Debug, Clone)]
pub struct MethodInfo {
    pub params: Vec<FnParamTy>,
    pub ret: Ty,
    pub visibility: Visibility,
    pub is_static: bool,
    pub is_abstract: bool,
}

#[derive(Debug, Clone)]
pub struct AccessorInfo {
    pub ty: Ty,
    pub visibility: Visibility,
    pub is_static: bool,
    pub is_abstract: bool,
}

#[derive(Debug, Clone)]
pub struct ClassInfo {
    pub name: String,
    pub type_params: Vec<String>,
    pub is_abstract: bool,
    pub extends: Option<(String, Vec<Ty>)>,
    pub implements: Vec<(String, Vec<Ty>)>,
    pub fields: HashMap<String, FieldInfo>,
    pub constructor_params: Option<Vec<FnParamTy>>,
    pub constructor_visibility: Visibility,
    pub methods: HashMap<String, MethodInfo>,
    pub getters: HashMap<String, AccessorInfo>,
    pub setters: HashMap<String, AccessorInfo>,
}

#[derive(Debug, Clone)]
pub struct InterfaceInfo {
    pub name: String,
    pub type_params: Vec<String>,
    pub extends: Vec<(String, Vec<Ty>)>,
    pub fields: HashMap<String, (bool, Ty)>,
    pub methods: HashMap<String, (Vec<FnParamTy>, Ty)>,
}

#[derive(Debug, Clone, Default)]
pub struct ModuleTypeExports {
    pub values: HashMap<String, Ty>,
    pub classes: HashMap<String, String>,
    pub interfaces: HashMap<String, String>,
    /// (type parameters, body type)
    pub types: HashMap<String, (Vec<String>, Ty)>,
}

pub struct TypeChecker {
    scopes: Vec<HashMap<String, Ty>>,
    type_scopes: Vec<HashMap<String, Ty>>,
    generic_alias_scopes: Vec<HashMap<String, (Vec<String>, Ty)>>,
    type_param_scopes: Vec<HashMap<String, Ty>>,
    class_aliases: Vec<HashMap<String, String>>,
    interface_aliases: Vec<HashMap<String, String>>,
    classes: HashMap<String, ClassInfo>,
    interfaces: HashMap<String, InterfaceInfo>,
    module_exports: HashMap<usize, ModuleTypeExports>,
    return_stack: Vec<Option<Ty>>,
    loop_depth: usize,
    current_class: Option<String>,
    in_constructor: bool,
    in_static: bool,
    next_type_id: usize,
    current_module: Option<usize>,
}

impl TypeChecker {
    pub fn new() -> Self {
        let mut tc = Self {
            scopes: vec![HashMap::new()],
            type_scopes: vec![HashMap::new()],
            generic_alias_scopes: vec![HashMap::new()],
            type_param_scopes: Vec::new(),
            class_aliases: vec![HashMap::new()],
            interface_aliases: vec![HashMap::new()],
            classes: HashMap::new(),
            interfaces: HashMap::new(),
            module_exports: HashMap::new(),
            return_stack: Vec::new(),
            loop_depth: 0,
            current_class: None,
            in_constructor: false,
            in_static: false,
            next_type_id: 0,
            current_module: None,
        };
        tc.register_builtins();
        tc
    }

    pub fn check_program(&mut self, program: &Program) -> Result<(), TexforgeError> {
        self.hoist_decls(&program.stmts)?;
        for stmt in &program.stmts {
            self.check_stmt(stmt)?;
        }
        Ok(())
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
        self.type_scopes.push(HashMap::new());
        self.generic_alias_scopes.push(HashMap::new());
        self.class_aliases.push(HashMap::new());
        self.interface_aliases.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
        self.type_scopes.pop();
        self.generic_alias_scopes.pop();
        self.class_aliases.pop();
        self.interface_aliases.pop();
    }

    fn lookup_generic_alias(&self, name: &str) -> Option<(Vec<String>, Ty)> {
        for scope in self.generic_alias_scopes.iter().rev() {
            if let Some(v) = scope.get(name) {
                return Some(v.clone());
            }
        }
        None
    }

    fn lookup_type_param(&self, name: &str) -> Option<Ty> {
        for scope in self.type_param_scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(t.clone());
            }
        }
        None
    }

    fn push_type_params(&mut self, params: &[String]) {
        let mut scope = HashMap::new();
        for p in params {
            scope.insert(p.clone(), Ty::TypeParam(p.clone()));
        }
        self.type_param_scopes.push(scope);
    }

    fn pop_type_params(&mut self) {
        self.type_param_scopes.pop();
    }

    fn current_class_ty(&self) -> Option<Ty> {
        let id = self.current_class.clone()?;
        let params = self
            .classes
            .get(&id)
            .map(|c| {
                c.type_params
                    .iter()
                    .map(|p| Ty::TypeParam(p.clone()))
                    .collect()
            })
            .unwrap_or_default();
        Some(Ty::Class(id, params))
    }

    fn substitute_type(ty: &Ty, subs: &HashMap<String, Ty>) -> Ty {
        match ty {
            Ty::TypeParam(name) => subs.get(name).cloned().unwrap_or_else(|| ty.clone()),
            Ty::Array(inner) => Ty::Array(Box::new(Self::substitute_type(inner, subs))),
            Ty::Tuple(items) => Ty::Tuple(
                items
                    .iter()
                    .map(|i| Self::substitute_type(i, subs))
                    .collect(),
            ),
            Ty::Object(fields) => Ty::Object(
                fields
                    .iter()
                    .map(|f| ObjFieldTy {
                        name: f.name.clone(),
                        optional: f.optional,
                        ty: Self::substitute_type(&f.ty, subs),
                    })
                    .collect(),
            ),
            Ty::Union(items) => Ty::Union(
                items
                    .iter()
                    .map(|i| Self::substitute_type(i, subs))
                    .collect(),
            ),
            Ty::Function { params, ret } => Ty::Function {
                params: params
                    .iter()
                    .map(|p| FnParamTy {
                        name: p.name.clone(),
                        optional: p.optional,
                        ty: Self::substitute_type(&p.ty, subs),
                    })
                    .collect(),
                ret: Box::new(Self::substitute_type(ret, subs)),
            },
            Ty::Class(id, args) => Ty::Class(
                id.clone(),
                args.iter()
                    .map(|a| Self::substitute_type(a, subs))
                    .collect(),
            ),
            Ty::Interface(id, args) => Ty::Interface(
                id.clone(),
                args.iter()
                    .map(|a| Self::substitute_type(a, subs))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn class_subs(&self, id: &str, args: &[Ty]) -> HashMap<String, Ty> {
        let mut subs = HashMap::new();
        if let Some(info) = self.classes.get(id) {
            for (p, a) in info.type_params.iter().zip(args.iter()) {
                subs.insert(p.clone(), a.clone());
            }
        }
        subs
    }

    fn interface_subs(&self, id: &str, args: &[Ty]) -> HashMap<String, Ty> {
        let mut subs = HashMap::new();
        if let Some(info) = self.interfaces.get(id) {
            for (p, a) in info.type_params.iter().zip(args.iter()) {
                subs.insert(p.clone(), a.clone());
            }
        }
        subs
    }

    fn class_alias_arity(&self, name: &str) -> Option<usize> {
        let id = self.lookup_class_alias(name)?;
        Some(
            self.classes
                .get(&id)
                .map(|c| c.type_params.len())
                .unwrap_or(0),
        )
    }

    fn interface_alias_arity(&self, name: &str) -> Option<usize> {
        let id = self.lookup_interface_alias(name)?;
        Some(
            self.interfaces
                .get(&id)
                .map(|c| c.type_params.len())
                .unwrap_or(0),
        )
    }

    fn define_type_alias(&mut self, name: String, ty: Ty) {
        if let Some(scope) = self.type_scopes.last_mut() {
            scope.insert(name, ty);
        }
    }

    fn lookup_type_alias(&self, name: &str) -> Option<Ty> {
        for scope in self.type_scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(t.clone());
            }
        }
        None
    }

    fn lookup_class_alias(&self, name: &str) -> Option<String> {
        for scope in self.class_aliases.iter().rev() {
            if let Some(id) = scope.get(name) {
                return Some(id.clone());
            }
        }
        None
    }

    fn lookup_interface_alias(&self, name: &str) -> Option<String> {
        for scope in self.interface_aliases.iter().rev() {
            if let Some(id) = scope.get(name) {
                return Some(id.clone());
            }
        }
        None
    }

    fn define_class_alias(&mut self, local: String, id: String) {
        if let Some(scope) = self.class_aliases.last_mut() {
            scope.insert(local, id);
        }
    }

    fn define_interface_alias(&mut self, local: String, id: String) {
        if let Some(scope) = self.interface_aliases.last_mut() {
            scope.insert(local, id);
        }
    }

    fn ensure_class_id(&mut self, name: &str) -> String {
        if let Some(existing) = self.lookup_class_alias(name) {
            return existing;
        }
        self.next_type_id += 1;
        let id = format!(
            "m{}::{}#{}",
            self.current_module.unwrap_or(0),
            name,
            self.next_type_id
        );
        self.define_class_alias(name.to_string(), id.clone());
        id
    }

    fn ensure_interface_id(&mut self, name: &str) -> String {
        if let Some(existing) = self.lookup_interface_alias(name) {
            return existing;
        }
        self.next_type_id += 1;
        let id = format!(
            "m{}::{}#{}",
            self.current_module.unwrap_or(0),
            name,
            self.next_type_id
        );
        self.define_interface_alias(name.to_string(), id.clone());
        id
    }

    fn define_var(&mut self, name: String, ty: Ty) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, ty);
        }
    }

    fn lookup_var(&self, name: &str) -> Option<Ty> {
        for scope in self.scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(t.clone());
            }
        }
        None
    }

    fn register_builtins(&mut self) {
        let num = Ty::Number;
        let str_t = Ty::String;
        let bool_t = Ty::Bool;
        let px = Ty::Pixel;
        let gray = Ty::Gray;
        let rgb = Ty::RGB;
        let rgba = Ty::RGBA;
        let mat = Ty::Material;

        let p = |name: &str, ty: Ty, optional: bool| FnParamTy {
            name: name.to_string(),
            optional,
            ty,
        };
        let fn_t = |params: Vec<FnParamTy>, ret: Ty| Ty::Function {
            params,
            ret: Box::new(ret),
        };

        // Math & utility
        for name in [
            "sin", "cos", "tan", "asin", "acos", "atan", "sqrt", "floor", "ceil", "round", "fract",
            "exp", "log",
        ] {
            self.define_var(
                name.into(),
                fn_t(vec![p("x", num.clone(), false)], num.clone()),
            );
        }
        for name in ["min", "max", "pow", "mod", "atan2", "step"] {
            self.define_var(
                name.into(),
                fn_t(
                    vec![p("a", num.clone(), false), p("b", num.clone(), false)],
                    num.clone(),
                ),
            );
        }
        self.define_var(
            "abs".into(),
            fn_t(
                vec![p("x", Ty::Union(vec![num.clone(), gray.clone()]), false)],
                Ty::Any,
            ),
        );
        self.define_var(
            "lerp".into(),
            fn_t(
                vec![
                    p("a", Ty::Any, false),
                    p("b", Ty::Any, false),
                    p("t", num.clone(), false),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "smoothstep".into(),
            fn_t(
                vec![
                    p("edge0", num.clone(), false),
                    p("edge1", num.clone(), false),
                    p("x", Ty::Union(vec![num.clone(), gray.clone()]), false),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "clamp".into(),
            fn_t(
                vec![
                    p("val", Ty::Any, false),
                    p("minVal", num.clone(), true),
                    p("maxVal", num.clone(), true),
                ],
                Ty::Any,
            ),
        );
        self.define_var("PI".into(), num.clone());
        self.define_var("TAU".into(), num.clone());
        self.define_var(
            "print".into(),
            fn_t(vec![p("value", Ty::Any, true)], Ty::Void),
        );
        self.define_var(
            "range".into(),
            fn_t(
                vec![
                    p("start", num.clone(), false),
                    p("end", num.clone(), true),
                    p("step", num.clone(), true),
                ],
                Ty::Array(Box::new(num.clone())),
            ),
        );

        // Pixel / Color constructors
        self.define_var(
            "pixel".into(),
            fn_t(
                vec![
                    p("r", num.clone(), false),
                    p("g", num.clone(), false),
                    p("b", num.clone(), false),
                    p("a", num.clone(), true),
                ],
                px.clone(),
            ),
        );
        self.define_var(
            "rgb".into(),
            fn_t(
                vec![
                    p("r", num.clone(), false),
                    p("g", num.clone(), false),
                    p("b", num.clone(), false),
                ],
                px.clone(),
            ),
        );
        self.define_var(
            "rgba".into(),
            fn_t(
                vec![
                    p("r", num.clone(), false),
                    p("g", num.clone(), false),
                    p("b", num.clone(), false),
                    p("a", num.clone(), false),
                ],
                px.clone(),
            ),
        );
        self.define_var(
            "hex".into(),
            fn_t(vec![p("code", str_t.clone(), false)], px.clone()),
        );
        self.define_var(
            "gray".into(),
            fn_t(vec![p("value", num.clone(), false)], gray.clone()),
        );
        self.define_var(
            "uniformGray".into(),
            fn_t(vec![p("value", num.clone(), false)], gray.clone()),
        );
        self.define_var(
            "uniformRGB".into(),
            fn_t(
                vec![
                    p("rOrPixel", Ty::Union(vec![num.clone(), px.clone()]), false),
                    p("g", num.clone(), true),
                    p("b", num.clone(), true),
                ],
                rgb.clone(),
            ),
        );
        self.define_var(
            "uniformRGBA".into(),
            fn_t(
                vec![
                    p("rOrPixel", Ty::Union(vec![num.clone(), px.clone()]), false),
                    p("g", num.clone(), true),
                    p("b", num.clone(), true),
                    p("a", num.clone(), true),
                ],
                rgba.clone(),
            ),
        );

        // Generators
        self.define_var(
            "perlin".into(),
            fn_t(
                vec![
                    p("scale", num.clone(), true),
                    p("octaves", num.clone(), true),
                    p("persistence", num.clone(), true),
                    p("lacunarity", num.clone(), true),
                    p("seed", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "fbm".into(),
            fn_t(
                vec![
                    p("scale", num.clone(), true),
                    p("octaves", num.clone(), true),
                    p("persistence", num.clone(), true),
                    p("lacunarity", num.clone(), true),
                    p("seed", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "voronoi".into(),
            fn_t(
                vec![
                    p("scale", num.clone(), true),
                    p("jitter", num.clone(), true),
                    p("mode", str_t.clone(), true),
                    p("seed", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "brick".into(),
            fn_t(
                vec![
                    p("cols", num.clone(), true),
                    p("rows", num.clone(), true),
                    p("mortarX", num.clone(), true),
                    p("mortarY", num.clone(), true),
                    p("bevel", num.clone(), true),
                    p("offset", num.clone(), true),
                    p("seed", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "checker".into(),
            fn_t(
                vec![p("cols", num.clone(), true), p("rows", num.clone(), true)],
                gray.clone(),
            ),
        );
        self.define_var(
            "gradientLinear".into(),
            fn_t(vec![p("angleDeg", num.clone(), true)], gray.clone()),
        );
        self.define_var(
            "gradientRadial".into(),
            fn_t(
                vec![
                    p("cx", num.clone(), true),
                    p("cy", num.clone(), true),
                    p("radius", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "whiteNoise".into(),
            fn_t(vec![p("seed", num.clone(), true)], gray.clone()),
        );
        self.define_var(
            "shaderGray".into(),
            fn_t(
                vec![p(
                    "fn",
                    fn_t(
                        vec![p("u", num.clone(), false), p("v", num.clone(), false)],
                        num.clone(),
                    ),
                    false,
                )],
                gray.clone(),
            ),
        );
        self.define_var(
            "Pixel".into(),
            fn_t(
                vec![p(
                    "fn",
                    fn_t(
                        vec![p("u", num.clone(), false), p("v", num.clone(), false)],
                        num.clone(),
                    ),
                    false,
                )],
                gray.clone(),
            ),
        );
        self.define_var(
            "tileablePixel".into(),
            fn_t(
                vec![p(
                    "fn",
                    fn_t(
                        vec![p("u", num.clone(), false), p("v", num.clone(), false)],
                        num.clone(),
                    ),
                    false,
                )],
                gray.clone(),
            ),
        );
        self.define_var(
            "tileSampler".into(),
            fn_t(
                vec![
                    p("pattern", gray.clone(), false),
                    p("columns", num.clone(), false),
                    p("rows", num.clone(), false),
                    p("seed", num.clone(), true),
                    p("sizeRandom", num.clone(), true),
                    p("rotationRandom", num.clone(), true),
                    p("positionRandom", num.clone(), true),
                    p("scale", num.clone(), true),
                    p("valueMin", num.clone(), true),
                    p("valueMax", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "shaderRGB".into(),
            fn_t(
                vec![p(
                    "fn",
                    fn_t(
                        vec![p("u", num.clone(), false), p("v", num.clone(), false)],
                        px.clone(),
                    ),
                    false,
                )],
                rgb.clone(),
            ),
        );
        self.define_var(
            "shaderRGBA".into(),
            fn_t(
                vec![p(
                    "fn",
                    fn_t(
                        vec![p("u", num.clone(), false), p("v", num.clone(), false)],
                        px.clone(),
                    ),
                    false,
                )],
                rgba.clone(),
            ),
        );

        // Channel combiners & converters
        self.define_var(
            "combineRGB".into(),
            fn_t(
                vec![
                    p("r", gray.clone(), false),
                    p("g", gray.clone(), false),
                    p("b", gray.clone(), false),
                ],
                rgb.clone(),
            ),
        );
        self.define_var(
            "combineRGBA".into(),
            fn_t(
                vec![
                    p("r", gray.clone(), false),
                    p("g", gray.clone(), false),
                    p("b", gray.clone(), false),
                    p("a", gray.clone(), false),
                ],
                rgba.clone(),
            ),
        );
        self.define_var(
            "toRGB".into(),
            fn_t(vec![p("input", Ty::Any, false)], rgb.clone()),
        );
        self.define_var(
            "toRGBA".into(),
            fn_t(
                vec![p("input", Ty::Any, false), p("alpha", gray.clone(), true)],
                rgba.clone(),
            ),
        );
        self.define_var(
            "toGray".into(),
            fn_t(vec![p("input", Ty::Any, false)], gray.clone()),
        );

        // Filters & adjustments
        self.define_var(
            "invert".into(),
            fn_t(vec![p("input", Ty::Any, false)], Ty::Any),
        );
        self.define_var(
            "levels".into(),
            fn_t(
                vec![
                    p("input", Ty::Any, false),
                    p("inMin", num.clone(), false),
                    p("inMax", num.clone(), false),
                    p("gamma", num.clone(), true),
                    p("outMin", num.clone(), true),
                    p("outMax", num.clone(), true),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "histogramScan".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("position", num.clone(), false),
                    p("contrast", num.clone(), false),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "histogramScanNonUniform".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("positionMap", gray.clone(), false),
                    p("contrastMap", gray.clone(), false),
                    p("position", num.clone(), true),
                    p("contrast", num.clone(), true),
                    p("positionInfluence", num.clone(), true),
                    p("contrastInfluence", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "autoLevels".into(),
            fn_t(vec![p("input", gray.clone(), false)], gray.clone()),
        );
        self.define_var(
            "contrast".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("factor", num.clone(), false),
                    p("pivot", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "quantize".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("levels", num.clone(), false),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "threshold".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("threshold", num.clone(), false),
                    p("mode", str_t.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "histogramRange".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("range", num.clone(), false),
                    p("position", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "histogramShift".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("shift", num.clone(), false),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "histogramSelect".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("position", num.clone(), false),
                    p("range", num.clone(), true),
                    p("contrast", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "blur".into(),
            fn_t(
                vec![p("input", Ty::Any, false), p("radius", num.clone(), false)],
                Ty::Any,
            ),
        );
        self.define_var(
            "directionalBlur".into(),
            fn_t(
                vec![
                    p("input", Ty::Any, false),
                    p("angleDeg", num.clone(), false),
                    p("distance", num.clone(), false),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "warp".into(),
            fn_t(
                vec![
                    p("input", Ty::Any, false),
                    p("intensityMap", gray.clone(), false),
                    p("strength", num.clone(), false),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "directionalWarp".into(),
            fn_t(
                vec![
                    p("input", Ty::Any, false),
                    p("intensityMap", gray.clone(), false),
                    p("angleDeg", num.clone(), false),
                    p("strength", num.clone(), false),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "vectorWarp".into(),
            fn_t(
                vec![
                    p("input", Ty::Any, false),
                    p("vectorMap", rgb.clone(), false),
                    p("strength", num.clone(), false),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "floodFill".into(),
            fn_t(
                vec![
                    p("mask", gray.clone(), false),
                    p("threshold", num.clone(), true),
                    p("wrap", Ty::Bool, true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "floodFillToRandomGray".into(),
            fn_t(
                vec![
                    p("labels", gray.clone(), false),
                    p("seed", num.clone(), true),
                    p("min", num.clone(), true),
                    p("max", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "floodFillToRandomColor".into(),
            fn_t(
                vec![
                    p("labels", gray.clone(), false),
                    p("seed", num.clone(), true),
                ],
                rgb.clone(),
            ),
        );
        self.define_var(
            "floodFillToPosition".into(),
            fn_t(
                vec![
                    p("labels", gray.clone(), false),
                    p("axis", str_t.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "floodFillToBBoxSize".into(),
            fn_t(vec![p("labels", gray.clone(), false)], gray.clone()),
        );
        self.define_var(
            "floodFillToGradient".into(),
            fn_t(
                vec![
                    p("labels", gray.clone(), false),
                    p("angleDeg", num.clone(), true),
                    p("angleVariation", num.clone(), true),
                    p("seed", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "distanceField".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("threshold", num.clone(), true),
                    p("wrap", Ty::Bool, true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "bevelSmooth".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("distance", num.clone(), true),
                    p("direction", str_t.clone(), true),
                    p("threshold", num.clone(), true),
                    p("smoothness", num.clone(), true),
                    p("wrap", Ty::Bool, true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "slopeBlur".into(),
            fn_t(
                vec![
                    p("input", Ty::Any, false),
                    p("slopeMap", gray.clone(), false),
                    p("samples", num.clone(), true),
                    p("intensity", num.clone(), true),
                    p("mode", str_t.clone(), true),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "transform2D".into(),
            fn_t(
                vec![
                    p("input", Ty::Any, false),
                    p("scaleX", num.clone(), true),
                    p("scaleY", num.clone(), true),
                    p("offsetX", num.clone(), true),
                    p("offsetY", num.clone(), true),
                    p("rotationDeg", num.clone(), true),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "tile".into(),
            fn_t(
                vec![
                    p("input", Ty::Any, false),
                    p("repeatX", num.clone(), false),
                    p("repeatY", num.clone(), true),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "normalFromHeight".into(),
            fn_t(
                vec![
                    p("height", gray.clone(), false),
                    p("strength", num.clone(), true),
                ],
                rgb.clone(),
            ),
        );
        self.define_var(
            "aoFromHeight".into(),
            fn_t(
                vec![
                    p("height", gray.clone(), false),
                    p("radius", num.clone(), true),
                    p("intensity", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "curvature".into(),
            fn_t(
                vec![
                    p("height", gray.clone(), false),
                    p("intensity", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "edgeDetect".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p("threshold", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "sharpen".into(),
            fn_t(
                vec![p("input", Ty::Any, false), p("amount", num.clone(), true)],
                Ty::Any,
            ),
        );
        self.define_var(
            "blend".into(),
            fn_t(
                vec![
                    p("base", Ty::Any, false),
                    p("top", Ty::Any, false),
                    p(
                        "opacityOrMask",
                        Ty::Union(vec![num.clone(), gray.clone()]),
                        true,
                    ),
                    p("mode", str_t.clone(), true),
                ],
                Ty::Any,
            ),
        );
        self.define_var(
            "gradientMap".into(),
            fn_t(
                vec![
                    p("input", gray.clone(), false),
                    p(
                        "stops",
                        Ty::Array(Box::new(Ty::Tuple(vec![num.clone(), px.clone()]))),
                        false,
                    ),
                ],
                rgba.clone(),
            ),
        );
        let color = Ty::Union(vec![rgb.clone(), rgba.clone()]);
        self.define_var(
            "colorToMask".into(),
            fn_t(
                vec![
                    p("input", color.clone(), false),
                    p("target", Ty::Union(vec![color.clone(), px.clone()]), false),
                    p("threshold", num.clone(), true),
                    p("fade", num.clone(), true),
                ],
                gray.clone(),
            ),
        );
        self.define_var(
            "channelMixer".into(),
            fn_t(
                vec![
                    p("input", color.clone(), false),
                    p("redWeights", Ty::Array(Box::new(num.clone())), true),
                    p("greenWeights", Ty::Array(Box::new(num.clone())), true),
                    p("blueWeights", Ty::Array(Box::new(num.clone())), true),
                    p("monochrome", Ty::Bool, true),
                ],
                rgb.clone(),
            ),
        );
        self.define_var(
            "quantizeColor".into(),
            fn_t(
                vec![
                    p("input", color.clone(), false),
                    p("redSteps", num.clone(), true),
                    p("greenSteps", num.clone(), true),
                    p("blueSteps", num.clone(), true),
                ],
                rgb.clone(),
            ),
        );
        self.define_var(
            "hsl".into(),
            fn_t(
                vec![
                    p("input", Ty::Union(vec![rgb.clone(), rgba.clone()]), false),
                    p("hueShift", num.clone(), true),
                    p("saturation", num.clone(), true),
                    p("lightness", num.clone(), true),
                ],
                Ty::Any,
            ),
        );

        // Material builder: all layers optional!
        let mat_opts = Ty::Object(vec![
            ObjFieldTy {
                name: "baseColor".into(),
                optional: true,
                ty: Ty::Union(vec![rgb.clone(), rgba.clone(), px.clone()]),
            },
            ObjFieldTy {
                name: "normal".into(),
                optional: true,
                ty: rgb.clone(),
            },
            ObjFieldTy {
                name: "roughness".into(),
                optional: true,
                ty: gray.clone(),
            },
            ObjFieldTy {
                name: "metallic".into(),
                optional: true,
                ty: gray.clone(),
            },
            ObjFieldTy {
                name: "height".into(),
                optional: true,
                ty: gray.clone(),
            },
            ObjFieldTy {
                name: "ambientOcclusion".into(),
                optional: true,
                ty: gray.clone(),
            },
            ObjFieldTy {
                name: "ao".into(),
                optional: true,
                ty: gray.clone(),
            },
            ObjFieldTy {
                name: "emissive".into(),
                optional: true,
                ty: Ty::Union(vec![rgb.clone(), rgba.clone(), px.clone()]),
            },
            ObjFieldTy {
                name: "opacity".into(),
                optional: true,
                ty: gray.clone(),
            },
            ObjFieldTy {
                name: "extra".into(),
                optional: true,
                ty: Ty::Any,
            },
        ]);
        self.define_var(
            "material".into(),
            fn_t(vec![p("layers", mat_opts.clone(), true)], mat.clone()),
        );
        self.define_var(
            "Material".into(),
            fn_t(vec![p("layers", mat_opts, true)], mat.clone()),
        );

        // output(target, optionsOrName, size?)
        let output_target = Ty::Union(vec![
            mat.clone(),
            rgba.clone(),
            rgb.clone(),
            gray.clone(),
            px.clone(),
        ]);
        let size_ty = Ty::Union(vec![Ty::Tuple(vec![num.clone(), num.clone()]), num.clone()]);
        let output_opts = Ty::Union(vec![
            str_t.clone(),
            Ty::Object(vec![
                ObjFieldTy {
                    name: "name".into(),
                    optional: false,
                    ty: str_t.clone(),
                },
                ObjFieldTy {
                    name: "size".into(),
                    optional: true,
                    ty: size_ty.clone(),
                },
                ObjFieldTy {
                    name: "outDir".into(),
                    optional: true,
                    ty: str_t,
                },
            ]),
        ]);
        self.define_var(
            "output".into(),
            fn_t(
                vec![
                    p("target", output_target, false),
                    p("options", output_opts, false),
                    p("size", size_ty, true),
                ],
                Ty::Void,
            ),
        );
        let _ = bool_t;
    }

    fn hoist_decls(&mut self, stmts: &[Stmt]) -> Result<(), TexforgeError> {
        // First pass: reserve scoped names for classes and interfaces so
        // declarations can refer to each other regardless of source order.
        for stmt in stmts {
            match &stmt.kind {
                StmtKind::InterfaceDecl {
                    name, type_params, ..
                } => {
                    if let Some(id) = self.lookup_interface_alias(name)
                        && self.interfaces.contains_key(&id)
                    {
                        continue;
                    }
                    let id = self.ensure_interface_id(name);
                    self.interfaces.insert(
                        id.clone(),
                        InterfaceInfo {
                            name: name.clone(),
                            type_params: type_params.clone(),
                            extends: Vec::new(),
                            fields: HashMap::new(),
                            methods: HashMap::new(),
                        },
                    );
                }
                StmtKind::ClassDecl {
                    name,
                    type_params,
                    is_abstract,
                    ..
                } => {
                    if let Some(id) = self.lookup_class_alias(name)
                        && self.classes.contains_key(&id)
                    {
                        continue;
                    }
                    let id = self.ensure_class_id(name);
                    self.classes.insert(
                        id.clone(),
                        ClassInfo {
                            name: name.clone(),
                            type_params: type_params.clone(),
                            is_abstract: *is_abstract,
                            extends: None,
                            implements: Vec::new(),
                            fields: HashMap::new(),
                            constructor_params: None,
                            constructor_visibility: Visibility::Public,
                            methods: HashMap::new(),
                            getters: HashMap::new(),
                            setters: HashMap::new(),
                        },
                    );
                }
                _ => {}
            }
        }

        // Second pass: resolve type aliases first so signatures can use them.
        for stmt in stmts {
            if let StmtKind::TypeAlias {
                name,
                type_params,
                ty,
            } = &stmt.kind
            {
                if type_params.is_empty() {
                    let resolved = self.resolve_type_expr(ty)?;
                    self.define_type_alias(name.clone(), resolved);
                } else {
                    self.push_type_params(type_params);
                    let resolved = self.resolve_type_expr(ty);
                    self.pop_type_params();
                    let resolved = resolved?;
                    if let Some(scope) = self.generic_alias_scopes.last_mut() {
                        scope.insert(name.clone(), (type_params.clone(), resolved));
                    }
                }
            }
        }

        for stmt in stmts {
            match &stmt.kind {
                StmtKind::InterfaceDecl {
                    name,
                    type_params,
                    extends,
                    fields,
                    methods,
                } => {
                    let id = self.lookup_interface_alias(name).ok_or_else(|| {
                        TexforgeError::type_err(
                            format!("Unknown interface '{}'", name),
                            Some(stmt.span),
                        )
                    })?;
                    self.push_type_params(type_params);
                    let resolved = (|| -> Result<_, TexforgeError> {
                        let mut resolved_extends = Vec::new();
                        for parent in extends {
                            match self.resolve_type_expr(parent)? {
                                Ty::Interface(pid, args) => resolved_extends.push((pid, args)),
                                _ => {
                                    return Err(TexforgeError::type_err(
                                        format!("Interface '{}' can only extend interfaces", name),
                                        Some(stmt.span),
                                    ));
                                }
                            }
                        }
                        let mut f_map = HashMap::new();
                        for f in fields {
                            f_map.insert(
                                f.name.clone(),
                                (f.optional, self.resolve_type_expr(&f.ty)?),
                            );
                        }
                        let mut m_map = HashMap::new();
                        for m in methods {
                            let params = self.resolve_params(&m.params)?;
                            let ret = match &m.ret_type {
                                Some(t) => self.resolve_type_expr(t)?,
                                None => Ty::Any,
                            };
                            m_map.insert(m.name.clone(), (params, ret));
                        }
                        Ok((resolved_extends, f_map, m_map))
                    })();
                    self.pop_type_params();
                    let (resolved_extends, f_map, m_map) = resolved?;
                    if let Some(info) = self.interfaces.get_mut(&id) {
                        info.extends = resolved_extends;
                        info.fields = f_map;
                        info.methods = m_map;
                    }
                }
                StmtKind::ClassDecl {
                    name,
                    type_params,
                    is_abstract,
                    extends,
                    implements,
                    fields,
                    constructor,
                    methods,
                } => {
                    let id = self.lookup_class_alias(name).ok_or_else(|| {
                        TexforgeError::type_err(
                            format!("Unknown class '{}'", name),
                            Some(stmt.span),
                        )
                    })?;
                    self.push_type_params(type_params);
                    let resolved = (|| -> Result<_, TexforgeError> {
                        if extends.len() > 1 {
                            return Err(TexforgeError::type_err(
                                "Classes support single inheritance; use interfaces for multiple contracts",
                                Some(stmt.span),
                            ));
                        }
                        let resolved_extends = match extends.first() {
                            Some(base) => match self.resolve_type_expr(base)? {
                                Ty::Class(bid, bargs) => Some((bid, bargs)),
                                _ => {
                                    return Err(TexforgeError::type_err(
                                        format!("Class '{}' can only extend a class", name),
                                        Some(stmt.span),
                                    ));
                                }
                            },
                            None => None,
                        };
                        let mut resolved_implements = Vec::new();
                        for iface in implements {
                            match self.resolve_type_expr(iface)? {
                                Ty::Interface(iid, iargs) => {
                                    resolved_implements.push((iid, iargs));
                                }
                                _ => {
                                    return Err(TexforgeError::type_err(
                                        format!("Class '{}' can only implement interfaces", name),
                                        Some(stmt.span),
                                    ));
                                }
                            }
                        }
                        let mut f_map = HashMap::new();
                        for f in fields {
                            let ty = match &f.ty {
                                Some(t) => self.resolve_type_expr(t)?,
                                None => Ty::Any,
                            };
                            f_map.insert(
                                f.name.clone(),
                                FieldInfo {
                                    ty,
                                    visibility: f.visibility,
                                    is_static: f.is_static,
                                    is_readonly: f.is_readonly,
                                },
                            );
                        }
                        let ctor_params = if let Some(c) = constructor {
                            Some(self.resolve_params(&c.params)?)
                        } else {
                            None
                        };
                        let ctor_visibility = constructor
                            .as_ref()
                            .map(|c| c.visibility)
                            .unwrap_or(Visibility::Public);
                        let mut m_map = HashMap::new();
                        let mut getters = HashMap::new();
                        let mut setters = HashMap::new();
                        for m in methods {
                            let params = self.resolve_params(&m.params)?;
                            let ret = match &m.ret_type {
                                Some(t) => self.resolve_type_expr(t)?,
                                None => Ty::Any,
                            };
                            match m.kind {
                                MethodKind::Getter => {
                                    getters.insert(
                                        m.name.clone(),
                                        AccessorInfo {
                                            ty: ret,
                                            visibility: m.visibility,
                                            is_static: m.is_static,
                                            is_abstract: m.is_abstract,
                                        },
                                    );
                                }
                                MethodKind::Setter => {
                                    let pty =
                                        params.first().map(|p| p.ty.clone()).unwrap_or(Ty::Any);
                                    setters.insert(
                                        m.name.clone(),
                                        AccessorInfo {
                                            ty: pty,
                                            visibility: m.visibility,
                                            is_static: m.is_static,
                                            is_abstract: m.is_abstract,
                                        },
                                    );
                                }
                                MethodKind::Method => {
                                    m_map.insert(
                                        m.name.clone(),
                                        MethodInfo {
                                            params,
                                            ret,
                                            visibility: m.visibility,
                                            is_static: m.is_static,
                                            is_abstract: m.is_abstract,
                                        },
                                    );
                                }
                            }
                        }
                        Ok((
                            resolved_extends,
                            resolved_implements,
                            f_map,
                            ctor_params,
                            ctor_visibility,
                            m_map,
                            getters,
                            setters,
                        ))
                    })();
                    self.pop_type_params();
                    let (
                        resolved_extends,
                        resolved_implements,
                        f_map,
                        ctor_params,
                        ctor_visibility,
                        m_map,
                        getters,
                        setters,
                    ) = resolved?;
                    if let Some(info) = self.classes.get_mut(&id) {
                        info.is_abstract = *is_abstract;
                        info.extends = resolved_extends;
                        info.implements = resolved_implements;
                        info.fields = f_map;
                        info.constructor_params = ctor_params;
                        info.constructor_visibility = ctor_visibility;
                        info.methods = m_map;
                        info.getters = getters;
                        info.setters = setters;
                    }
                }
                StmtKind::FnDecl {
                    name,
                    params,
                    ret_type,
                    ..
                } => {
                    let p_tys = self.resolve_params(params)?;
                    let r_ty = match ret_type {
                        Some(t) => self.resolve_type_expr(t)?,
                        None => Ty::Any,
                    };
                    self.define_var(
                        name.clone(),
                        Ty::Function {
                            params: p_tys,
                            ret: Box::new(r_ty),
                        },
                    );
                }
                _ => {}
            }
        }

        // Validate class inheritance / abstract contracts once signatures exist.
        for stmt in stmts {
            if let StmtKind::ClassDecl {
                name, is_abstract, ..
            } = &stmt.kind
            {
                let Some(id) = self.lookup_class_alias(name) else {
                    continue;
                };
                self.verify_abstract_contract(&id, *is_abstract, stmt.span)?;
            }
        }
        Ok(())
    }

    fn verify_abstract_contract(
        &self,
        class_id: &str,
        is_abstract: bool,
        span: Span,
    ) -> Result<(), TexforgeError> {
        let Some(info) = self.classes.get(class_id) else {
            return Ok(());
        };
        let mut chain: Vec<&ClassInfo> = Vec::new();
        let mut cur = info.extends.as_ref().map(|(b, _)| b.clone());
        while let Some(cid) = cur {
            let Some(ci) = self.classes.get(&cid) else {
                break;
            };
            chain.push(ci);
            cur = ci.extends.as_ref().map(|(b, _)| b.clone());
        }
        chain.reverse();
        let mut methods: HashMap<String, String> = HashMap::new();
        let mut getters: HashMap<String, String> = HashMap::new();
        let mut setters: HashMap<String, String> = HashMap::new();
        for ci in chain {
            for (name, m) in &ci.methods {
                if m.is_abstract {
                    methods.insert(name.clone(), ci.name.clone());
                } else {
                    methods.remove(name);
                }
            }
            for (name, g) in &ci.getters {
                if g.is_abstract {
                    getters.insert(name.clone(), ci.name.clone());
                } else {
                    getters.remove(name);
                }
            }
            for (name, st) in &ci.setters {
                if st.is_abstract {
                    setters.insert(name.clone(), ci.name.clone());
                } else {
                    setters.remove(name);
                }
            }
        }
        for (name, m) in &info.methods {
            if !m.is_abstract {
                methods.remove(name);
            }
        }
        for (name, g) in &info.getters {
            if !g.is_abstract {
                getters.remove(name);
            }
        }
        for (name, st) in &info.setters {
            if !st.is_abstract {
                setters.remove(name);
            }
        }
        if is_abstract {
            return Ok(());
        }
        if let Some((name, owner)) = methods.into_iter().next() {
            return Err(TexforgeError::type_err(
                format!(
                    "Class '{}' must implement abstract method '{}' from '{}'",
                    info.name, name, owner
                ),
                Some(span),
            ));
        }
        if let Some((name, owner)) = getters.into_iter().next() {
            return Err(TexforgeError::type_err(
                format!(
                    "Class '{}' must implement abstract getter '{}' from '{}'",
                    info.name, name, owner
                ),
                Some(span),
            ));
        }
        if let Some((name, owner)) = setters.into_iter().next() {
            return Err(TexforgeError::type_err(
                format!(
                    "Class '{}' must implement abstract setter '{}' from '{}'",
                    info.name, name, owner
                ),
                Some(span),
            ));
        }
        Ok(())
    }

    /// Type-checks a loaded module graph. Modules are processed in dependency
    /// order; each module gets its own value/type scope above the global
    /// builtins and standard library scope.
    pub fn check_loaded_program(&mut self, loaded: &LoadedProgram) -> Result<(), TexforgeError> {
        for &id in &loaded.order {
            let module = &loaded.modules[id];
            self.push_scope();
            self.current_module = Some(id);

            for import in &module.imports {
                let dep = self
                    .module_exports
                    .get(&import.module)
                    .cloned()
                    .ok_or_else(|| {
                        TexforgeError::type_err("Imported module was not checked", None)
                    })?;
                if let Some(default_name) = &import.default {
                    self.bind_imported_symbol(default_name, &dep, "default", None)?;
                }
                if let Some(namespace_name) = &import.namespace {
                    let obj_ty = self.namespace_object_type(&dep);
                    self.define_var(namespace_name.clone(), obj_ty);
                }
                for (imported, local) in &import.named {
                    self.bind_imported_symbol(local, &dep, imported, None)?;
                }
            }

            self.hoist_decls(&module.stmts)?;
            for stmt in &module.stmts {
                self.check_stmt(stmt)?;
            }

            let mut exports = ModuleTypeExports::default();
            for &dep_id in &module.reexport_all {
                let dep = self.module_exports.get(&dep_id).cloned().ok_or_else(|| {
                    TexforgeError::type_err("Re-exported module was not checked", None)
                })?;
                merge_dep_exports(&mut exports, &dep, true, None);
            }
            for exp in &module.exports {
                match &exp.source {
                    ExportSource::Local(local) => {
                        self.collect_local_export(&mut exports, &exp.exported, local, None)?;
                    }
                    ExportSource::Reexport {
                        module: dep_id,
                        imported,
                    } => {
                        let dep = self.module_exports.get(dep_id).cloned().ok_or_else(|| {
                            TexforgeError::type_err("Re-exported module was not checked", None)
                        })?;
                        if !merge_dep_exports(
                            &mut exports,
                            &dep,
                            false,
                            Some((&exp.exported, imported)),
                        ) {
                            return Err(TexforgeError::type_err(
                                format!("Module does not export '{}'", imported),
                                None,
                            ));
                        }
                    }
                    ExportSource::Namespace { module: dep_id } => {
                        let dep = self.module_exports.get(dep_id).cloned().ok_or_else(|| {
                            TexforgeError::type_err("Re-exported module was not checked", None)
                        })?;
                        let obj_ty = self.namespace_object_type(&dep);
                        exports.values.insert(exp.exported.clone(), obj_ty);
                    }
                    ExportSource::DefaultExpr => {
                        if let Some(expr) = &module.default_expr {
                            let ty = self.check_expr(expr, None)?;
                            exports.values.insert(exp.exported.clone(), ty);
                        }
                    }
                }
            }
            if let Some(expr) = &module.default_expr
                && !exports.values.contains_key("default")
            {
                let ty = self.check_expr(expr, None)?;
                exports.values.insert("default".to_string(), ty);
            }
            self.module_exports.insert(id, exports);
            self.pop_scope();
            self.current_module = None;
        }
        Ok(())
    }

    fn namespace_object_type(&self, dep: &ModuleTypeExports) -> Ty {
        let mut fields = Vec::new();
        let mut names: Vec<&String> = dep.values.keys().collect();
        names.sort();
        for name in names {
            fields.push(ObjFieldTy {
                name: name.clone(),
                optional: false,
                ty: dep.values[name].clone(),
            });
        }
        let mut class_names: Vec<&String> = dep.classes.keys().collect();
        class_names.sort();
        for name in class_names {
            fields.push(ObjFieldTy {
                name: name.clone(),
                optional: false,
                ty: Ty::ClassCtor(dep.classes[name].clone()),
            });
        }
        Ty::Object(fields)
    }

    fn bind_imported_symbol(
        &mut self,
        local: &str,
        dep: &ModuleTypeExports,
        imported: &str,
        span: Option<Span>,
    ) -> Result<(), TexforgeError> {
        let mut found = false;
        if let Some(ty) = dep.values.get(imported) {
            self.define_var(local.to_string(), ty.clone());
            found = true;
        }
        if let Some(cid) = dep.classes.get(imported) {
            self.define_class_alias(local.to_string(), cid.clone());
            found = true;
        }
        if let Some(iid) = dep.interfaces.get(imported) {
            self.define_interface_alias(local.to_string(), iid.clone());
            found = true;
        }
        if let Some((params, ty)) = dep.types.get(imported) {
            if params.is_empty() {
                self.define_type_alias(local.to_string(), ty.clone());
            } else if let Some(scope) = self.generic_alias_scopes.last_mut() {
                scope.insert(local.to_string(), (params.clone(), ty.clone()));
            }
            found = true;
        }
        if !found {
            return Err(TexforgeError::type_err(
                format!("Module does not export '{}'", imported),
                span,
            ));
        }
        Ok(())
    }

    fn collect_local_export(
        &self,
        exports: &mut ModuleTypeExports,
        exported: &str,
        local: &str,
        span: Option<Span>,
    ) -> Result<(), TexforgeError> {
        let mut found = false;
        if let Some(t) = self.lookup_var(local) {
            exports.values.insert(exported.to_string(), t);
            found = true;
        }
        if let Some(id) = self.lookup_class_alias(local) {
            exports.classes.insert(exported.to_string(), id);
            found = true;
        }
        if let Some(id) = self.lookup_interface_alias(local) {
            exports.interfaces.insert(exported.to_string(), id);
            found = true;
        }
        if let Some(t) = self.lookup_type_alias(local) {
            exports.types.insert(exported.to_string(), (Vec::new(), t));
            found = true;
        }
        if let Some((params, t)) = self.lookup_generic_alias(local) {
            exports.types.insert(exported.to_string(), (params, t));
            found = true;
        }
        if !found {
            return Err(TexforgeError::type_err(
                format!("Cannot export unknown binding '{}'", local),
                span,
            ));
        }
        Ok(())
    }

    fn resolve_params(&self, params: &[Param]) -> Result<Vec<FnParamTy>, TexforgeError> {
        let mut out = Vec::with_capacity(params.len());
        for p in params {
            let ty = match &p.ty {
                Some(t) => self.resolve_type_expr(t)?,
                None => Ty::Any,
            };
            out.push(FnParamTy {
                name: p.name.clone(),
                optional: p.optional || p.default.is_some(),
                ty,
            });
        }
        Ok(out)
    }

    fn resolve_type_expr(&self, te: &TypeExpr) -> Result<Ty, TexforgeError> {
        match te {
            TypeExpr::Named(name) => {
                if let Some(tp) = self.lookup_type_param(name) {
                    return Ok(tp);
                }
                match name.as_str() {
                    "number" => Ok(Ty::Number),
                    "string" => Ok(Ty::String),
                    "boolean" => Ok(Ty::Bool),
                    "null" => Ok(Ty::Null),
                    "void" => Ok(Ty::Void),
                    "any" => Ok(Ty::Any),
                    "Gray" => Ok(Ty::Gray),
                    "RGB" => Ok(Ty::RGB),
                    "RGBA" => Ok(Ty::RGBA),
                    "Material" => Ok(Ty::Material),
                    other => {
                        if let Some(id) = self.lookup_class_alias(other) {
                            let arity = self.class_alias_arity(other).unwrap_or(0);
                            if arity > 0 {
                                return Err(TexforgeError::type_err(
                                    format!(
                                        "Generic class '{}' expects {} type argument(s)",
                                        other, arity
                                    ),
                                    None,
                                ));
                            }
                            Ok(Ty::Class(id, Vec::new()))
                        } else if let Some(id) = self.lookup_interface_alias(other) {
                            let arity = self.interface_alias_arity(other).unwrap_or(0);
                            if arity > 0 {
                                return Err(TexforgeError::type_err(
                                    format!(
                                        "Generic interface '{}' expects {} type argument(s)",
                                        other, arity
                                    ),
                                    None,
                                ));
                            }
                            Ok(Ty::Interface(id, Vec::new()))
                        } else if let Some(alias) = self.lookup_generic_alias(other) {
                            if alias.0.is_empty() {
                                Ok(alias.1)
                            } else {
                                Err(TexforgeError::type_err(
                                    format!(
                                        "Generic type '{}' expects {} type argument(s)",
                                        other,
                                        alias.0.len()
                                    ),
                                    None,
                                ))
                            }
                        } else if let Some(alias) = self.lookup_type_alias(other) {
                            Ok(alias)
                        } else {
                            Err(TexforgeError::type_err(
                                format!("Unknown type '{}'", other),
                                None,
                            ))
                        }
                    }
                }
            }
            TypeExpr::Generic { name, args } => {
                let mut resolved_args = Vec::with_capacity(args.len());
                for a in args {
                    resolved_args.push(self.resolve_type_expr(a)?);
                }
                if name == "Array" {
                    if resolved_args.len() != 1 {
                        return Err(TexforgeError::type_err(
                            "Array expects one type argument",
                            None,
                        ));
                    }
                    return Ok(Ty::Array(Box::new(resolved_args.remove(0))));
                }
                if let Some(id) = self.lookup_class_alias(name) {
                    let arity = self.class_alias_arity(name).unwrap_or(0);
                    if resolved_args.len() != arity {
                        return Err(TexforgeError::type_err(
                            format!(
                                "Class '{}' expects {} type argument(s), got {}",
                                name,
                                arity,
                                resolved_args.len()
                            ),
                            None,
                        ));
                    }
                    return Ok(Ty::Class(id, resolved_args));
                }
                if let Some(id) = self.lookup_interface_alias(name) {
                    let arity = self.interface_alias_arity(name).unwrap_or(0);
                    if resolved_args.len() != arity {
                        return Err(TexforgeError::type_err(
                            format!(
                                "Interface '{}' expects {} type argument(s), got {}",
                                name,
                                arity,
                                resolved_args.len()
                            ),
                            None,
                        ));
                    }
                    return Ok(Ty::Interface(id, resolved_args));
                }
                if let Some((params, body)) = self.lookup_generic_alias(name) {
                    if params.len() != resolved_args.len() {
                        return Err(TexforgeError::type_err(
                            format!(
                                "Type '{}' expects {} type argument(s), got {}",
                                name,
                                params.len(),
                                resolved_args.len()
                            ),
                            None,
                        ));
                    }
                    let subs: HashMap<String, Ty> =
                        params.into_iter().zip(resolved_args.into_iter()).collect();
                    return Ok(Self::substitute_type(&body, &subs));
                }
                Err(TexforgeError::type_err(
                    format!("Unknown generic type '{}'", name),
                    None,
                ))
            }
            TypeExpr::Array(inner) => Ok(Ty::Array(Box::new(self.resolve_type_expr(inner)?))),
            TypeExpr::Tuple(items) => {
                let mut resolved = Vec::with_capacity(items.len());
                for item in items {
                    resolved.push(self.resolve_type_expr(item)?);
                }
                Ok(Ty::Tuple(resolved))
            }
            TypeExpr::Object(fields) => {
                let mut resolved = Vec::with_capacity(fields.len());
                for f in fields {
                    resolved.push(ObjFieldTy {
                        name: f.name.clone(),
                        optional: f.optional,
                        ty: self.resolve_type_expr(&f.ty)?,
                    });
                }
                Ok(Ty::Object(resolved))
            }
            TypeExpr::Function { params, ret } => {
                let mut p_tys = Vec::with_capacity(params.len());
                for p in params {
                    p_tys.push(FnParamTy {
                        name: p.name.clone(),
                        optional: p.optional,
                        ty: self.resolve_type_expr(&p.ty)?,
                    });
                }
                Ok(Ty::Function {
                    params: p_tys,
                    ret: Box::new(self.resolve_type_expr(ret)?),
                })
            }
            TypeExpr::Union(items) => {
                let mut resolved = Vec::with_capacity(items.len());
                for item in items {
                    resolved.push(self.resolve_type_expr(item)?);
                }
                Ok(Ty::Union(resolved))
            }
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<(), TexforgeError> {
        match &stmt.kind {
            StmtKind::VarDecl { name, ty, init, .. } => {
                let annotated = match ty {
                    Some(t) => Some(self.resolve_type_expr(t)?),
                    None => None,
                };
                let init_ty = match init {
                    Some(expr) => Some(self.check_expr(expr, annotated.as_ref())?),
                    None => None,
                };
                let final_ty = match (annotated, init_ty) {
                    (Some(ann), Some(val)) => {
                        if !self.is_assignable(&val, &ann) {
                            return Err(TexforgeError::type_err(
                                format!(
                                    "Cannot assign {:?} to variable '{}' of type {:?}",
                                    val, name, ann
                                ),
                                Some(stmt.span),
                            ));
                        }
                        ann
                    }
                    (Some(ann), None) => ann,
                    (None, Some(val)) => val,
                    (None, None) => Ty::Any,
                };
                self.define_var(name.clone(), final_ty);
                Ok(())
            }
            StmtKind::FnDecl {
                name,
                params,
                ret_type,
                body,
            } => {
                let p_tys = self.resolve_params(params)?;
                let r_ty = match ret_type {
                    Some(t) => Some(self.resolve_type_expr(t)?),
                    None => None,
                };
                // Ensure nested function declarations are registered
                self.define_var(
                    name.clone(),
                    Ty::Function {
                        params: p_tys.clone(),
                        ret: Box::new(r_ty.clone().unwrap_or(Ty::Any)),
                    },
                );
                self.push_scope();
                for (param, pty) in params.iter().zip(p_tys.iter()) {
                    if let Some(def) = &param.default {
                        let def_ty = self.check_expr(def, Some(&pty.ty))?;
                        if !self.is_assignable(&def_ty, &pty.ty) {
                            return Err(TexforgeError::type_err(
                                format!("Default value for '{}' has incompatible type", param.name),
                                Some(param.span),
                            ));
                        }
                    }
                    self.define_var(param.name.clone(), pty.ty.clone());
                }
                self.return_stack.push(r_ty);
                self.hoist_decls(body)?;
                for s in body {
                    self.check_stmt(s)?;
                }
                self.return_stack.pop();
                self.pop_scope();
                Ok(())
            }
            StmtKind::InterfaceDecl { .. } | StmtKind::TypeAlias { .. } => Ok(()),
            StmtKind::ClassDecl {
                name,
                type_params,
                is_abstract,
                extends: _,
                implements: _,
                fields,
                constructor,
                methods,
            } => {
                let class_id = self.lookup_class_alias(name).ok_or_else(|| {
                    TexforgeError::type_err(format!("Unknown class '{}'", name), Some(stmt.span))
                })?;
                let info = self.classes.get(&class_id).cloned().ok_or_else(|| {
                    TexforgeError::type_err(format!("Unknown class '{}'", name), Some(stmt.span))
                })?;
                if let Some((base_id, _)) = &info.extends
                    && !self.classes.contains_key(base_id)
                {
                    return Err(TexforgeError::type_err(
                        format!("Class '{}' extends unknown class", name),
                        Some(stmt.span),
                    ));
                }
                for (iid, iargs) in &info.implements {
                    let class_args: Vec<Ty> = info
                        .type_params
                        .iter()
                        .map(|p| Ty::TypeParam(p.clone()))
                        .collect();
                    self.verify_class_implements(&class_id, &class_args, iid, iargs, stmt.span)?;
                }
                let prev_class = self.current_class.replace(class_id.clone());
                let prev_in_static = std::mem::replace(&mut self.in_static, false);
                let prev_in_ctor = std::mem::replace(&mut self.in_constructor, false);
                self.push_type_params(type_params);
                let result = (|| -> Result<(), TexforgeError> {
                    for f in fields {
                        if let Some(init) = &f.init {
                            let ann = match &f.ty {
                                Some(t) => Some(self.resolve_type_expr(t)?),
                                None => None,
                            };
                            self.in_static = f.is_static;
                            let val_ty = self.check_expr(init, ann.as_ref())?;
                            self.in_static = false;
                            if let Some(ann_ty) = ann {
                                if !self.is_assignable(&val_ty, &ann_ty) {
                                    return Err(TexforgeError::type_err(
                                        format!(
                                            "Field '{}' initializer has incompatible type",
                                            f.name
                                        ),
                                        Some(f.span),
                                    ));
                                }
                            }
                        }
                    }
                    if let Some(ctor) = constructor {
                        self.in_constructor = true;
                        self.in_static = false;
                        self.push_scope();
                        let p_tys = self.resolve_params(&ctor.params)?;
                        for (param, pty) in ctor.params.iter().zip(p_tys.iter()) {
                            if let Some(def) = &param.default {
                                let dt = self.check_expr(def, Some(&pty.ty))?;
                                if !self.is_assignable(&dt, &pty.ty) {
                                    return Err(TexforgeError::type_err(
                                        format!(
                                            "Default value for '{}' has incompatible type",
                                            param.name
                                        ),
                                        Some(param.span),
                                    ));
                                }
                            }
                            self.define_var(param.name.clone(), pty.ty.clone());
                        }
                        self.return_stack.push(Some(Ty::Void));
                        self.hoist_decls(&ctor.body)?;
                        for s in &ctor.body {
                            self.check_stmt(s)?;
                        }
                        self.return_stack.pop();
                        self.pop_scope();
                        self.in_constructor = false;
                    }
                    for m in methods {
                        if m.kind == MethodKind::Getter && !m.params.is_empty() {
                            return Err(TexforgeError::type_err(
                                format!("Getter '{}' must not take parameters", m.name),
                                Some(m.span),
                            ));
                        }
                        if m.kind == MethodKind::Setter && m.params.len() != 1 {
                            return Err(TexforgeError::type_err(
                                format!("Setter '{}' must take exactly one parameter", m.name),
                                Some(m.span),
                            ));
                        }
                        if m.is_abstract && !*is_abstract {
                            return Err(TexforgeError::type_err(
                                format!(
                                    "Abstract method '{}' is only allowed in an abstract class",
                                    m.name
                                ),
                                Some(m.span),
                            ));
                        }
                        if m.is_abstract && m.body.is_some() {
                            return Err(TexforgeError::type_err(
                                format!("Abstract method '{}' cannot have a body", m.name),
                                Some(m.span),
                            ));
                        }
                        let Some(body) = &m.body else {
                            continue;
                        };
                        self.in_static = m.is_static;
                        self.push_scope();
                        let p_tys = self.resolve_params(&m.params)?;
                        let r_ty = match &m.ret_type {
                            Some(t) => Some(self.resolve_type_expr(t)?),
                            None => None,
                        };
                        for (param, pty) in m.params.iter().zip(p_tys.iter()) {
                            if let Some(def) = &param.default {
                                let dt = self.check_expr(def, Some(&pty.ty))?;
                                if !self.is_assignable(&dt, &pty.ty) {
                                    return Err(TexforgeError::type_err(
                                        format!(
                                            "Default value for '{}' has incompatible type",
                                            param.name
                                        ),
                                        Some(param.span),
                                    ));
                                }
                            }
                            self.define_var(param.name.clone(), pty.ty.clone());
                        }
                        let expected_ret = match m.kind {
                            MethodKind::Setter => Some(Ty::Void),
                            _ => r_ty,
                        };
                        self.return_stack.push(expected_ret);
                        self.hoist_decls(body)?;
                        for s in body {
                            self.check_stmt(s)?;
                        }
                        self.return_stack.pop();
                        self.pop_scope();
                        self.in_static = false;
                    }
                    Ok(())
                })();
                self.pop_type_params();
                self.current_class = prev_class;
                self.in_static = prev_in_static;
                self.in_constructor = prev_in_ctor;
                result?;
                Ok(())
            }
            StmtKind::Import { .. } => Err(TexforgeError::type_err(
                "'import' is only allowed at module top level",
                Some(stmt.span),
            )),
            StmtKind::Export(_)
            | StmtKind::ExportNamed(_)
            | StmtKind::ExportNamedFrom { .. }
            | StmtKind::ExportAll { .. }
            | StmtKind::ExportDefault(_)
            | StmtKind::ExportDefaultDecl(_) => Err(TexforgeError::type_err(
                "'export' is only allowed at module top level",
                Some(stmt.span),
            )),
            StmtKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.check_expr(cond, Some(&Ty::Bool))?;
                self.push_scope();
                for s in then_branch {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
                if let Some(eb) = else_branch {
                    self.push_scope();
                    for s in eb {
                        self.check_stmt(s)?;
                    }
                    self.pop_scope();
                }
                Ok(())
            }
            StmtKind::While { cond, body } => {
                self.check_expr(cond, Some(&Ty::Bool))?;
                self.loop_depth += 1;
                self.push_scope();
                for s in body {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
                self.loop_depth -= 1;
                Ok(())
            }
            StmtKind::For {
                init,
                cond,
                step,
                body,
            } => {
                self.push_scope();
                if let Some(i) = init {
                    self.check_stmt(i)?;
                }
                if let Some(c) = cond {
                    self.check_expr(c, Some(&Ty::Bool))?;
                }
                if let Some(st) = step {
                    self.check_expr(st, None)?;
                }
                self.loop_depth += 1;
                for s in body {
                    self.check_stmt(s)?;
                }
                self.loop_depth -= 1;
                self.pop_scope();
                Ok(())
            }
            StmtKind::ForOf {
                name,
                iterable,
                body,
                ..
            } => {
                let iter_ty = self.check_expr(iterable, None)?;
                let elem_ty = match iter_ty {
                    Ty::Array(inner) => *inner,
                    Ty::Tuple(items) => {
                        if items.is_empty() {
                            Ty::Any
                        } else {
                            Ty::Union(items)
                        }
                    }
                    Ty::String => Ty::String,
                    Ty::Any => Ty::Any,
                    other => {
                        return Err(TexforgeError::type_err(
                            format!("Cannot iterate over type {:?}", other),
                            Some(stmt.span),
                        ));
                    }
                };
                self.push_scope();
                self.define_var(name.clone(), elem_ty);
                self.loop_depth += 1;
                for s in body {
                    self.check_stmt(s)?;
                }
                self.loop_depth -= 1;
                self.pop_scope();
                Ok(())
            }
            StmtKind::Return(expr) => {
                let Some(expected) = self.return_stack.last().cloned() else {
                    return Err(TexforgeError::type_err(
                        "'return' outside of function",
                        Some(stmt.span),
                    ));
                };
                match (expr, expected) {
                    (Some(e), Some(exp)) => {
                        let actual = self.check_expr(e, Some(&exp))?;
                        if !self.is_assignable(&actual, &exp) {
                            return Err(TexforgeError::type_err(
                                format!("Return type {:?} is not assignable to {:?}", actual, exp),
                                Some(stmt.span),
                            ));
                        }
                    }
                    (Some(e), None) => {
                        self.check_expr(e, None)?;
                    }
                    (None, Some(exp)) => {
                        if !self.is_assignable(&Ty::Void, &exp) {
                            return Err(TexforgeError::type_err(
                                format!("Function expects return value of type {:?}", exp),
                                Some(stmt.span),
                            ));
                        }
                    }
                    (None, None) => {}
                }
                Ok(())
            }
            StmtKind::Break | StmtKind::Continue => {
                if self.loop_depth == 0 {
                    return Err(TexforgeError::type_err(
                        "Loop control statement outside of loop",
                        Some(stmt.span),
                    ));
                }
                Ok(())
            }
            StmtKind::Block(stmts) => {
                self.push_scope();
                self.hoist_decls(stmts)?;
                for s in stmts {
                    self.check_stmt(s)?;
                }
                self.pop_scope();
                Ok(())
            }
            StmtKind::ExprStmt(expr) => {
                self.check_expr(expr, None)?;
                Ok(())
            }
        }
    }

    fn check_visibility(
        &self,
        owner: &str,
        visibility: Visibility,
        member: &str,
        span: Span,
    ) -> Result<(), TexforgeError> {
        let allowed = match visibility {
            Visibility::Public => true,
            Visibility::Private => self.current_class.as_deref() == Some(owner),
            Visibility::Protected => match self.current_class.as_deref() {
                Some(cur) => cur == owner || self.is_subclass(cur, owner),
                None => false,
            },
        };
        if allowed {
            Ok(())
        } else {
            let label = match visibility {
                Visibility::Private => "private",
                Visibility::Protected => "protected",
                Visibility::Public => "public",
            };
            Err(TexforgeError::type_err(
                format!(
                    "Member '{}' is {} and cannot be accessed here",
                    member, label
                ),
                Some(span),
            ))
        }
    }

    fn check_constructor_visibility(
        &self,
        class_id: &str,
        info: &ClassInfo,
        span: Span,
    ) -> Result<(), TexforgeError> {
        self.check_visibility(class_id, info.constructor_visibility, "constructor", span)
    }

    fn verify_class_implements(
        &self,
        class_id: &str,
        class_args: &[Ty],
        iface_id: &str,
        iface_args: &[Ty],
        span: Span,
    ) -> Result<(), TexforgeError> {
        let mut visited: Vec<(String, Vec<Ty>)> = Vec::new();
        self.verify_class_implements_rec(
            class_id,
            class_args,
            iface_id,
            iface_args,
            span,
            &mut visited,
        )
    }

    fn verify_class_implements_rec(
        &self,
        class_id: &str,
        class_args: &[Ty],
        iface_id: &str,
        iface_args: &[Ty],
        span: Span,
        visited: &mut Vec<(String, Vec<Ty>)>,
    ) -> Result<(), TexforgeError> {
        let key = (iface_id.to_string(), iface_args.to_vec());
        if visited.contains(&key) {
            return Ok(());
        }
        visited.push(key);
        let Some(iface) = self.interfaces.get(iface_id) else {
            return Err(TexforgeError::type_err(
                format!("Class implements unknown interface '{}'", iface_id),
                Some(span),
            ));
        };
        let class_name = self
            .classes
            .get(class_id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| class_id.to_string());
        let subs = self.interface_subs(iface_id, iface_args);
        for (parent_id, parent_args) in &iface.extends {
            let mapped: Vec<Ty> = parent_args
                .iter()
                .map(|a| Self::substitute_type(a, &subs))
                .collect();
            self.verify_class_implements_rec(
                class_id, class_args, parent_id, &mapped, span, visited,
            )?;
        }
        let class_subs = self.class_subs(class_id, class_args);
        for (fname, (optional, fty)) in &iface.fields {
            if *optional {
                continue;
            }
            let expected = Self::substitute_type(fty, &subs);
            match self.lookup_class_field_raw(class_id, fname) {
                Some(f) => {
                    let actual = Self::substitute_type(&f.ty, &class_subs);
                    if !self.is_assignable(&actual, &expected) {
                        return Err(TexforgeError::type_err(
                            format!(
                                "Class '{}' field '{}' has incompatible type for interface '{}'",
                                class_name, fname, iface.name
                            ),
                            Some(span),
                        ));
                    }
                }
                None => {
                    return Err(TexforgeError::type_err(
                        format!(
                            "Class '{}' missing required field '{}' from interface '{}'",
                            class_name, fname, iface.name
                        ),
                        Some(span),
                    ));
                }
            }
        }
        for (mname, (iparams, iret)) in &iface.methods {
            match self.lookup_class_method_raw(class_id, mname) {
                Some(m) => {
                    if m.params.len() > iparams.len()
                        && m.params[iparams.len()..].iter().any(|p| !p.optional)
                    {
                        return Err(TexforgeError::type_err(
                            format!(
                                "Class '{}' method '{}' requires too many arguments for interface '{}'",
                                class_name, mname, iface.name
                            ),
                            Some(span),
                        ));
                    }
                    let expected_ret = Self::substitute_type(iret, &subs);
                    let actual_ret = Self::substitute_type(&m.ret, &class_subs);
                    if !self.is_assignable(&actual_ret, &expected_ret) {
                        return Err(TexforgeError::type_err(
                            format!(
                                "Class '{}' method '{}' has incompatible return type for interface '{}'",
                                class_name, mname, iface.name
                            ),
                            Some(span),
                        ));
                    }
                    for (cp, ip) in m.params.iter().zip(iparams.iter()) {
                        let expected = Self::substitute_type(&ip.ty, &subs);
                        let actual = Self::substitute_type(&cp.ty, &class_subs);
                        if !self.is_assignable(&actual, &expected) {
                            return Err(TexforgeError::type_err(
                                format!(
                                    "Class '{}' method '{}' parameter '{}' has incompatible type for interface '{}'",
                                    class_name, mname, cp.name, iface.name
                                ),
                                Some(span),
                            ));
                        }
                    }
                }
                None => {
                    return Err(TexforgeError::type_err(
                        format!(
                            "Class '{}' missing required method '{}' from interface '{}'",
                            class_name, mname, iface.name
                        ),
                        Some(span),
                    ));
                }
            }
        }
        Ok(())
    }

    fn lookup_class_field_in(
        &self,
        class_id: &str,
        args: &[Ty],
        field: &str,
    ) -> Option<(String, FieldInfo)> {
        let info = self.classes.get(class_id)?;
        let subs = self.class_subs(class_id, args);
        if let Some(f) = info.fields.get(field) {
            return Some((
                class_id.to_string(),
                FieldInfo {
                    ty: Self::substitute_type(&f.ty, &subs),
                    visibility: f.visibility,
                    is_static: f.is_static,
                    is_readonly: f.is_readonly,
                },
            ));
        }
        let (bid, bargs) = info.extends.as_ref()?;
        let bargs: Vec<Ty> = bargs
            .iter()
            .map(|a| Self::substitute_type(a, &subs))
            .collect();
        self.lookup_class_field_in(bid, &bargs, field)
    }

    fn lookup_class_field_raw(&self, class_id: &str, field: &str) -> Option<FieldInfo> {
        let info = self.classes.get(class_id)?;
        if let Some(f) = info.fields.get(field) {
            return Some(f.clone());
        }
        let (bid, _) = info.extends.as_ref()?;
        self.lookup_class_field_raw(bid, field)
    }

    fn lookup_class_method_in(
        &self,
        class_id: &str,
        args: &[Ty],
        method: &str,
    ) -> Option<(String, MethodInfo)> {
        let info = self.classes.get(class_id)?;
        let subs = self.class_subs(class_id, args);
        if let Some(m) = info.methods.get(method) {
            return Some((
                class_id.to_string(),
                MethodInfo {
                    params: m
                        .params
                        .iter()
                        .map(|p| FnParamTy {
                            name: p.name.clone(),
                            optional: p.optional,
                            ty: Self::substitute_type(&p.ty, &subs),
                        })
                        .collect(),
                    ret: Self::substitute_type(&m.ret, &subs),
                    visibility: m.visibility,
                    is_static: m.is_static,
                    is_abstract: m.is_abstract,
                },
            ));
        }
        let (bid, bargs) = info.extends.as_ref()?;
        let bargs: Vec<Ty> = bargs
            .iter()
            .map(|a| Self::substitute_type(a, &subs))
            .collect();
        self.lookup_class_method_in(bid, &bargs, method)
    }

    fn lookup_class_method_raw(&self, class_id: &str, method: &str) -> Option<MethodInfo> {
        let info = self.classes.get(class_id)?;
        if let Some(m) = info.methods.get(method) {
            return Some(m.clone());
        }
        let (bid, _) = info.extends.as_ref()?;
        self.lookup_class_method_raw(bid, method)
    }

    fn lookup_class_getter_in(
        &self,
        class_id: &str,
        args: &[Ty],
        prop: &str,
    ) -> Option<(String, AccessorInfo)> {
        let info = self.classes.get(class_id)?;
        let subs = self.class_subs(class_id, args);
        if let Some(g) = info.getters.get(prop) {
            return Some((
                class_id.to_string(),
                AccessorInfo {
                    ty: Self::substitute_type(&g.ty, &subs),
                    visibility: g.visibility,
                    is_static: g.is_static,
                    is_abstract: g.is_abstract,
                },
            ));
        }
        let (bid, bargs) = info.extends.as_ref()?;
        let bargs: Vec<Ty> = bargs
            .iter()
            .map(|a| Self::substitute_type(a, &subs))
            .collect();
        self.lookup_class_getter_in(bid, &bargs, prop)
    }

    fn lookup_class_setter_in(
        &self,
        class_id: &str,
        args: &[Ty],
        prop: &str,
    ) -> Option<(String, AccessorInfo)> {
        let info = self.classes.get(class_id)?;
        let subs = self.class_subs(class_id, args);
        if let Some(st) = info.setters.get(prop) {
            return Some((
                class_id.to_string(),
                AccessorInfo {
                    ty: Self::substitute_type(&st.ty, &subs),
                    visibility: st.visibility,
                    is_static: st.is_static,
                    is_abstract: st.is_abstract,
                },
            ));
        }
        let (bid, bargs) = info.extends.as_ref()?;
        let bargs: Vec<Ty> = bargs
            .iter()
            .map(|a| Self::substitute_type(a, &subs))
            .collect();
        self.lookup_class_setter_in(bid, &bargs, prop)
    }

    fn check_assignment_target(&mut self, target: &Expr) -> Result<Ty, TexforgeError> {
        if let ExprKind::Member { object, property } = &target.kind {
            let oty = self.check_expr(object, None)?;
            match oty {
                Ty::Class(cid, args) => {
                    if let Some((owner, setter)) =
                        self.lookup_class_setter_in(&cid, &args, property)
                        && !setter.is_static
                    {
                        self.check_visibility(&owner, setter.visibility, property, target.span)?;
                        return Ok(setter.ty);
                    }
                    if let Some((owner, f)) = self.lookup_class_field_in(&cid, &args, property)
                        && !f.is_static
                    {
                        self.check_visibility(&owner, f.visibility, property, target.span)?;
                        if f.is_readonly
                            && !(self.current_class.as_deref() == Some(owner.as_str())
                                && self.in_constructor)
                        {
                            return Err(TexforgeError::type_err(
                                format!("Cannot assign to readonly field '{}'", property),
                                Some(target.span),
                            ));
                        }
                        return Ok(f.ty);
                    }
                    if let Some((owner, g)) = self.lookup_class_getter_in(&cid, &args, property)
                        && !g.is_static
                    {
                        self.check_visibility(&owner, g.visibility, property, target.span)?;
                        return Err(TexforgeError::type_err(
                            format!("Property '{}' is read-only (getter only)", property),
                            Some(target.span),
                        ));
                    }
                    if self.lookup_class_method_in(&cid, &args, property).is_some() {
                        return Err(TexforgeError::type_err(
                            format!("Cannot assign to method '{}'", property),
                            Some(target.span),
                        ));
                    }
                    return Err(TexforgeError::type_err(
                        format!("Class has no member '{}'", property),
                        Some(target.span),
                    ));
                }
                Ty::ClassCtor(cid) => {
                    let args: Vec<Ty> = self
                        .classes
                        .get(&cid)
                        .map(|c| {
                            c.type_params
                                .iter()
                                .map(|p| Ty::TypeParam(p.clone()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some((owner, setter)) =
                        self.lookup_class_setter_in(&cid, &args, property)
                        && setter.is_static
                    {
                        self.check_visibility(&owner, setter.visibility, property, target.span)?;
                        return Ok(setter.ty);
                    }
                    if let Some((owner, f)) = self.lookup_class_field_in(&cid, &args, property)
                        && f.is_static
                    {
                        self.check_visibility(&owner, f.visibility, property, target.span)?;
                        if f.is_readonly {
                            return Err(TexforgeError::type_err(
                                format!("Cannot assign to readonly static field '{}'", property),
                                Some(target.span),
                            ));
                        }
                        return Ok(f.ty);
                    }
                    if let Some((owner, g)) = self.lookup_class_getter_in(&cid, &args, property)
                        && g.is_static
                    {
                        self.check_visibility(&owner, g.visibility, property, target.span)?;
                        return Err(TexforgeError::type_err(
                            format!("Static property '{}' is read-only (getter only)", property),
                            Some(target.span),
                        ));
                    }
                    return Err(TexforgeError::type_err(
                        format!("Class has no static member '{}'", property),
                        Some(target.span),
                    ));
                }
                _ => {}
            }
        }
        self.check_expr(target, None)
    }

    fn ty_contains_type_param(ty: &Ty) -> bool {
        match ty {
            Ty::TypeParam(_) => true,
            Ty::Array(inner) => Self::ty_contains_type_param(inner),
            Ty::Tuple(items) | Ty::Union(items) => items.iter().any(Self::ty_contains_type_param),
            Ty::Object(fields) => fields.iter().any(|f| Self::ty_contains_type_param(&f.ty)),
            Ty::Function { params, ret } => {
                params.iter().any(|p| Self::ty_contains_type_param(&p.ty))
                    || Self::ty_contains_type_param(ret)
            }
            Ty::Class(_, args) | Ty::Interface(_, args) => {
                args.iter().any(Self::ty_contains_type_param)
            }
            _ => false,
        }
    }

    fn unify_type_params(pattern: &Ty, actual: &Ty, out: &mut HashMap<String, Ty>) {
        match pattern {
            Ty::TypeParam(name) => {
                out.entry(name.clone()).or_insert_with(|| actual.clone());
            }
            Ty::Array(p) => {
                if let Ty::Array(a) = actual {
                    Self::unify_type_params(p, a, out);
                }
            }
            Ty::Tuple(ps) => {
                if let Ty::Tuple(as_) = actual {
                    for (p, a) in ps.iter().zip(as_.iter()) {
                        Self::unify_type_params(p, a, out);
                    }
                }
            }
            Ty::Union(ps) => {
                if let Ty::Union(as_) = actual {
                    for (p, a) in ps.iter().zip(as_.iter()) {
                        Self::unify_type_params(p, a, out);
                    }
                }
            }
            Ty::Object(ps) => {
                if let Ty::Object(as_) = actual {
                    for p in ps {
                        if let Some(a) = as_.iter().find(|f| f.name == p.name) {
                            Self::unify_type_params(&p.ty, &a.ty, out);
                        }
                    }
                }
            }
            Ty::Function {
                params: pp,
                ret: pr,
            } => {
                if let Ty::Function {
                    params: ap,
                    ret: ar,
                } = actual
                {
                    for (p, a) in pp.iter().zip(ap.iter()) {
                        Self::unify_type_params(&p.ty, &a.ty, out);
                    }
                    Self::unify_type_params(pr, ar, out);
                }
            }
            Ty::Class(pid, pargs) => {
                if let Ty::Class(aid, aargs) = actual
                    && pid == aid
                {
                    for (p, a) in pargs.iter().zip(aargs.iter()) {
                        Self::unify_type_params(p, a, out);
                    }
                }
            }
            Ty::Interface(pid, pargs) => {
                if let Ty::Interface(aid, aargs) = actual
                    && pid == aid
                {
                    for (p, a) in pargs.iter().zip(aargs.iter()) {
                        Self::unify_type_params(p, a, out);
                    }
                }
            }
            _ => {}
        }
    }

    fn check_ctor_args(
        &mut self,
        class_name: &str,
        cparams: Option<&[FnParamTy]>,
        args: &[Expr],
        span: Span,
    ) -> Result<(), TexforgeError> {
        if let Some(cparams) = cparams {
            let min_args = cparams.iter().filter(|p| !p.optional).count();
            if args.len() < min_args || args.len() > cparams.len() {
                return Err(TexforgeError::type_err(
                    format!(
                        "Constructor for '{}' expects {}..={} arguments, got {}",
                        class_name,
                        min_args,
                        cparams.len(),
                        args.len()
                    ),
                    Some(span),
                ));
            }
            for (arg, param) in args.iter().zip(cparams.iter()) {
                let at = self.check_expr(arg, Some(&param.ty))?;
                if !self.is_assignable(&at, &param.ty) {
                    return Err(TexforgeError::type_err(
                        format!(
                            "Constructor argument '{}' has type {:?}, expected {:?}",
                            param.name, at, param.ty
                        ),
                        Some(arg.span),
                    ));
                }
            }
        } else {
            for arg in args {
                self.check_expr(arg, None)?;
            }
        }
        Ok(())
    }

    fn check_expr(&mut self, expr: &Expr, expected: Option<&Ty>) -> Result<Ty, TexforgeError> {
        match &expr.kind {
            ExprKind::Number(_) => Ok(Ty::Number),
            ExprKind::String(_) => Ok(Ty::String),
            ExprKind::Bool(_) => Ok(Ty::Bool),
            ExprKind::Null => Ok(Ty::Null),
            ExprKind::Ident(name) => {
                if let Some(ty) = self.lookup_var(name) {
                    Ok(ty)
                } else if let Some(id) = self.lookup_class_alias(name) {
                    Ok(Ty::ClassCtor(id))
                } else {
                    Err(TexforgeError::type_err(
                        format!("Undefined identifier '{}'", name),
                        Some(expr.span),
                    ))
                }
            }
            ExprKind::This => {
                if let Some(c) = &self.current_class {
                    if self.in_static {
                        Ok(Ty::ClassCtor(c.clone()))
                    } else {
                        match self.current_class_ty() {
                            Some(t) => Ok(t),
                            None => Err(TexforgeError::type_err(
                                "'this' can only be used inside a class",
                                Some(expr.span),
                            )),
                        }
                    }
                } else {
                    Err(TexforgeError::type_err(
                        "'this' can only be used inside a class",
                        Some(expr.span),
                    ))
                }
            }
            ExprKind::Super => {
                if let Some(c) = &self.current_class {
                    if self.in_static {
                        if let Some((base, _)) = self.classes.get(c).and_then(|i| i.extends.clone())
                        {
                            return Ok(Ty::ClassCtor(base));
                        }
                    }
                    if let Some((base, raw_args)) =
                        self.classes.get(c).and_then(|i| i.extends.clone())
                    {
                        Ok(Ty::Class(base, raw_args))
                    } else {
                        Err(TexforgeError::type_err(
                            format!("Class '{}' has no base class", c),
                            Some(expr.span),
                        ))
                    }
                } else {
                    Err(TexforgeError::type_err(
                        "'super' can only be used inside a class",
                        Some(expr.span),
                    ))
                }
            }
            ExprKind::Array(items) | ExprKind::Tuple(items) => {
                // If expected is a Tuple (or union containing Tuple), check elements against tuple types
                if let Some(exp) = expected {
                    if let Some(tuple_tys) = self.extract_tuple_expectation(exp, items.len()) {
                        let mut out = Vec::with_capacity(items.len());
                        for (item, ety) in items.iter().zip(tuple_tys.iter()) {
                            let actual = self.check_expr(item, Some(ety))?;
                            out.push(actual);
                        }
                        return Ok(Ty::Tuple(out));
                    }
                }
                let elem_hint = match expected {
                    Some(Ty::Array(inner)) => Some(inner.as_ref()),
                    _ => None,
                };
                let mut elem_tys = Vec::with_capacity(items.len());
                for item in items {
                    elem_tys.push(self.check_expr(item, elem_hint)?);
                }
                if elem_tys.is_empty() {
                    return Ok(Ty::Array(Box::new(Ty::Any)));
                }
                let first = &elem_tys[0];
                if elem_tys.iter().all(|t| t == first) {
                    Ok(Ty::Array(Box::new(first.clone())))
                } else {
                    Ok(Ty::Tuple(elem_tys))
                }
            }
            ExprKind::Object(props) => {
                // If expected is Material, check as Material layers
                if matches!(expected, Some(Ty::Material)) {
                    for p in props {
                        if let ObjectProp::KeyValue { value, .. } = p {
                            self.check_expr(value, None)?;
                        }
                    }
                    return Ok(Ty::Material);
                }
                let mut fields = Vec::new();
                for p in props {
                    match p {
                        ObjectProp::KeyValue { key, value } => {
                            let hint = expected.and_then(|e| self.lookup_expected_field(e, key));
                            let vty = self.check_expr(value, hint.as_ref())?;
                            fields.push(ObjFieldTy {
                                name: key.clone(),
                                optional: false,
                                ty: vty,
                            });
                        }
                        ObjectProp::Shorthand(name) => {
                            let vty = self.lookup_var(name).ok_or_else(|| {
                                TexforgeError::type_err(
                                    format!("Undefined identifier '{}'", name),
                                    Some(expr.span),
                                )
                            })?;
                            fields.push(ObjFieldTy {
                                name: name.clone(),
                                optional: false,
                                ty: vty,
                            });
                        }
                        ObjectProp::Spread(e) => {
                            let sty = self.check_expr(e, None)?;
                            if let Ty::Object(sfields) = sty {
                                fields.extend(sfields);
                            }
                        }
                    }
                }
                Ok(Ty::Object(fields))
            }
            ExprKind::Unary { op, expr: inner } => {
                let it = self.check_expr(inner, None)?;
                match op {
                    UnaryOp::Not => Ok(Ty::Bool),
                    UnaryOp::Neg | UnaryOp::Plus => match it {
                        Ty::Number | Ty::Gray | Ty::RGB | Ty::RGBA | Ty::Pixel | Ty::Any => Ok(it),
                        other => Err(TexforgeError::type_err(
                            format!("Unary operator cannot be applied to {:?}", other),
                            Some(expr.span),
                        )),
                    },
                }
            }
            ExprKind::Binary { op, left, right } => {
                let lt = self.check_expr(left, None)?;
                let rt = self.check_expr(right, None)?;
                self.check_binary_op(*op, lt, rt, expr.span)
            }
            ExprKind::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                self.check_expr(cond, Some(&Ty::Bool))?;
                let tt = self.check_expr(then_expr, expected)?;
                let et = self.check_expr(else_expr, expected)?;
                if tt == et {
                    Ok(tt)
                } else {
                    Ok(Ty::Union(vec![tt, et]))
                }
            }
            ExprKind::Assign { target, op, value } => {
                let tt = self.check_assignment_target(target)?;
                let vt = self.check_expr(value, Some(&tt))?;
                if *op == AssignOp::Assign {
                    if !self.is_assignable(&vt, &tt) {
                        return Err(TexforgeError::type_err(
                            format!("Cannot assign {:?} to {:?}", vt, tt),
                            Some(expr.span),
                        ));
                    }
                    Ok(tt)
                } else {
                    let bin = match op {
                        AssignOp::AddAssign => BinaryOp::Add,
                        AssignOp::SubAssign => BinaryOp::Sub,
                        AssignOp::MulAssign => BinaryOp::Mul,
                        AssignOp::DivAssign => BinaryOp::Div,
                        AssignOp::Assign => unreachable!(),
                    };
                    let result = self.check_binary_op(bin, tt.clone(), vt, expr.span)?;
                    if !self.is_assignable(&result, &tt) {
                        return Err(TexforgeError::type_err(
                            format!("Result {:?} is not assignable to {:?}", result, tt),
                            Some(expr.span),
                        ));
                    }
                    Ok(result)
                }
            }
            ExprKind::Call { callee, args } => {
                // `super(...)` constructor call
                if matches!(callee.kind, ExprKind::Super) {
                    for arg in args {
                        self.check_expr(arg, None)?;
                    }
                    return Ok(Ty::Void);
                }
                let cty = self.check_expr(callee, None)?;
                match cty {
                    Ty::Function { params, ret } => {
                        let min_args = params.iter().filter(|p| !p.optional).count();
                        if args.len() < min_args || args.len() > params.len() {
                            return Err(TexforgeError::type_err(
                                format!(
                                    "Expected {}..={} arguments, got {}",
                                    min_args,
                                    params.len(),
                                    args.len()
                                ),
                                Some(expr.span),
                            ));
                        }
                        for (arg, param) in args.iter().zip(params.iter()) {
                            let at = self.check_expr(arg, Some(&param.ty))?;
                            if !self.is_assignable(&at, &param.ty) {
                                return Err(TexforgeError::type_err(
                                    format!(
                                        "Argument for '{}' has type {:?}, expected {:?}",
                                        param.name, at, param.ty
                                    ),
                                    Some(arg.span),
                                ));
                            }
                        }
                        Ok(*ret)
                    }
                    Ty::Any => {
                        for arg in args {
                            self.check_expr(arg, None)?;
                        }
                        Ok(Ty::Any)
                    }
                    other => Err(TexforgeError::type_err(
                        format!("Cannot call value of type {:?}", other),
                        Some(expr.span),
                    )),
                }
            }
            ExprKind::New {
                callee,
                type_args,
                args,
            } => {
                let (class_id, callee_label, callee_ty) =
                    if let ExprKind::Ident(name) = &callee.kind {
                        if let Some(id) = self.lookup_class_alias(name) {
                            (id.clone(), name.clone(), Ty::ClassCtor(id))
                        } else {
                            let ty = self.check_expr(callee, None)?;
                            (String::new(), name.clone(), ty)
                        }
                    } else {
                        let ty = self.check_expr(callee, None)?;
                        (String::new(), "constructor".to_string(), ty)
                    };
                let (class_id, provided_args) = match callee_ty {
                    Ty::ClassCtor(id) => {
                        let info = self.classes.get(&id).cloned().ok_or_else(|| {
                            TexforgeError::type_err(
                                format!("Unknown class '{}'", callee_label),
                                Some(expr.span),
                            )
                        })?;
                        let resolved_ts = type_args
                            .iter()
                            .map(|t| self.resolve_type_expr(t))
                            .collect::<Result<Vec<_>, _>>()?;
                        let args_ty = if resolved_ts.len() == info.type_params.len() {
                            resolved_ts
                        } else if resolved_ts.is_empty() && info.type_params.len() > 0 {
                            let mut inferred: HashMap<String, Ty> = HashMap::new();
                            if let Some(cparams) = &info.constructor_params {
                                for (arg, param) in args.iter().zip(cparams.iter()) {
                                    if Self::ty_contains_type_param(&param.ty) {
                                        let actual = self.check_expr(arg, None)?;
                                        Self::unify_type_params(&param.ty, &actual, &mut inferred);
                                    }
                                }
                            }
                            info.type_params
                                .iter()
                                .map(|name| inferred.get(name).cloned().unwrap_or(Ty::Any))
                                .collect()
                        } else {
                            return Err(TexforgeError::type_err(
                                format!(
                                    "Class '{}' expects {} type argument(s), got {}",
                                    info.name,
                                    info.type_params.len(),
                                    resolved_ts.len()
                                ),
                                Some(expr.span),
                            ));
                        };
                        self.check_constructor_visibility(&id, &info, expr.span)?;
                        if info.is_abstract {
                            return Err(TexforgeError::type_err(
                                format!("Cannot instantiate abstract class '{}'", info.name),
                                Some(expr.span),
                            ));
                        }
                        let subs = self.class_subs(&id, &args_ty);
                        let cparams = info.constructor_params.as_ref().map(|ps| {
                            ps.iter()
                                .map(|p| FnParamTy {
                                    name: p.name.clone(),
                                    optional: p.optional,
                                    ty: Self::substitute_type(&p.ty, &subs),
                                })
                                .collect::<Vec<_>>()
                        });
                        self.check_ctor_args(&info.name, cparams.as_deref(), args, expr.span)?;
                        (id, args_ty)
                    }
                    Ty::Any => {
                        for arg in args {
                            self.check_expr(arg, None)?;
                        }
                        return Ok(Ty::Any);
                    }
                    other => {
                        let _ = class_id;
                        return Err(TexforgeError::type_err(
                            format!("Cannot construct value of type {:?}", other),
                            Some(expr.span),
                        ));
                    }
                };
                Ok(Ty::Class(class_id, provided_args))
            }
            ExprKind::Member { object, property } => {
                let oty = self.check_expr(object, None)?;
                self.lookup_member_type(&oty, property, expr.span)
            }
            ExprKind::Index { object, index } => {
                let oty = self.check_expr(object, None)?;
                let ity = self.check_expr(index, Some(&Ty::Number))?;
                if !self.is_assignable(&ity, &Ty::Number) && !self.is_assignable(&ity, &Ty::String)
                {
                    return Err(TexforgeError::type_err(
                        format!("Invalid index type {:?}", ity),
                        Some(index.span),
                    ));
                }
                match oty {
                    Ty::Array(inner) => Ok(*inner),
                    Ty::Tuple(items) => {
                        if let ExprKind::Number(n) = index.kind {
                            let idx = n as usize;
                            if (idx as f64 - n).abs() < f64::EPSILON && idx < items.len() {
                                return Ok(items[idx].clone());
                            }
                        }
                        if items.is_empty() {
                            Ok(Ty::Any)
                        } else {
                            Ok(Ty::Union(items))
                        }
                    }
                    Ty::String => Ok(Ty::String),
                    Ty::Any | Ty::Object(_) => Ok(Ty::Any),
                    other => Err(TexforgeError::type_err(
                        format!("Cannot index type {:?}", other),
                        Some(expr.span),
                    )),
                }
            }
            ExprKind::Match { subject, arms } => {
                self.check_expr(subject, None)?;
                let mut result_types: Vec<Ty> = Vec::new();
                for arm in arms {
                    let arm_ty = self.check_expr(&arm.body, expected)?;
                    if !result_types.contains(&arm_ty) {
                        result_types.push(arm_ty);
                    }
                }
                if result_types.is_empty() {
                    Ok(Ty::Null)
                } else if result_types.len() == 1 {
                    Ok(result_types.remove(0))
                } else {
                    Ok(Ty::Union(result_types))
                }
            }
            ExprKind::ArrowFn {
                params,
                ret_type,
                body,
            } => {
                let expected_fn = match expected {
                    Some(Ty::Function {
                        params: ep,
                        ret: er,
                    }) => Some((ep.clone(), er.as_ref().clone())),
                    _ => None,
                };
                let mut p_tys = Vec::with_capacity(params.len());
                for (idx, p) in params.iter().enumerate() {
                    let ty = match &p.ty {
                        Some(t) => self.resolve_type_expr(t)?,
                        None => expected_fn
                            .as_ref()
                            .and_then(|(ep, _)| ep.get(idx).map(|e| e.ty.clone()))
                            .unwrap_or(Ty::Any),
                    };
                    p_tys.push(FnParamTy {
                        name: p.name.clone(),
                        optional: p.optional || p.default.is_some(),
                        ty,
                    });
                }
                let explicit_ret = match ret_type {
                    Some(t) => Some(self.resolve_type_expr(t)?),
                    None => expected_fn.map(|(_, er)| er),
                };

                self.push_scope();
                for (p, pty) in params.iter().zip(p_tys.iter()) {
                    self.define_var(p.name.clone(), pty.ty.clone());
                }
                let inferred_ret = match body {
                    ArrowBody::Expr(e) => {
                        let actual = self.check_expr(e, explicit_ret.as_ref())?;
                        if let Some(exp) = &explicit_ret {
                            if !self.is_assignable(&actual, exp) {
                                self.pop_scope();
                                return Err(TexforgeError::type_err(
                                    format!(
                                        "Arrow function return {:?} is not assignable to {:?}",
                                        actual, exp
                                    ),
                                    Some(e.span),
                                ));
                            }
                            exp.clone()
                        } else {
                            actual
                        }
                    }
                    ArrowBody::Block(stmts) => {
                        self.return_stack.push(explicit_ret.clone());
                        self.hoist_decls(stmts)?;
                        for s in stmts {
                            self.check_stmt(s)?;
                        }
                        self.return_stack.pop();
                        explicit_ret.unwrap_or(Ty::Any)
                    }
                };
                self.pop_scope();

                Ok(Ty::Function {
                    params: p_tys,
                    ret: Box::new(inferred_ret),
                })
            }
        }
    }

    fn extract_tuple_expectation(&self, ty: &Ty, len: usize) -> Option<Vec<Ty>> {
        match ty {
            Ty::Tuple(items) if items.len() == len => Some(items.clone()),
            Ty::Union(variants) => variants
                .iter()
                .find_map(|v| self.extract_tuple_expectation(v, len)),
            _ => None,
        }
    }

    fn lookup_expected_field(&self, ty: &Ty, key: &str) -> Option<Ty> {
        match ty {
            Ty::Object(fields) => fields.iter().find(|f| f.name == key).map(|f| f.ty.clone()),
            Ty::Union(variants) => variants
                .iter()
                .find_map(|v| self.lookup_expected_field(v, key)),
            _ => None,
        }
    }

    fn check_binary_op(
        &self,
        op: BinaryOp,
        lt: Ty,
        rt: Ty,
        span: Span,
    ) -> Result<Ty, TexforgeError> {
        match op {
            BinaryOp::Eq | BinaryOp::Ne => Ok(Ty::Bool),
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                if (self.is_assignable(&lt, &Ty::Number) && self.is_assignable(&rt, &Ty::Number))
                    || (self.is_assignable(&lt, &Ty::String)
                        && self.is_assignable(&rt, &Ty::String))
                {
                    Ok(Ty::Bool)
                } else {
                    Err(TexforgeError::type_err(
                        format!("Cannot compare {:?} and {:?}", lt, rt),
                        Some(span),
                    ))
                }
            }
            BinaryOp::And | BinaryOp::Or => Ok(Ty::Bool),
            BinaryOp::Add => {
                if lt == Ty::String || rt == Ty::String {
                    return Ok(Ty::String);
                }
                self.arith_result_type(lt, rt, span)
            }
            BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
                self.arith_result_type(lt, rt, span)
            }
        }
    }

    fn arith_result_type(&self, lt: Ty, rt: Ty, span: Span) -> Result<Ty, TexforgeError> {
        use Ty::*;
        match (lt, rt) {
            (Any, _) | (_, Any) => Ok(Any),
            (Number, Number) => Ok(Number),
            (Gray, Gray) | (Gray, Number) | (Number, Gray) => Ok(Gray),
            (RGB, RGB)
            | (RGB, Gray)
            | (Gray, RGB)
            | (RGB, Number)
            | (Number, RGB)
            | (RGB, Pixel)
            | (Pixel, RGB) => Ok(RGB),
            (RGBA, RGBA)
            | (RGBA, RGB)
            | (RGB, RGBA)
            | (RGBA, Gray)
            | (Gray, RGBA)
            | (RGBA, Number)
            | (Number, RGBA)
            | (RGBA, Pixel)
            | (Pixel, RGBA) => Ok(RGBA),
            (Pixel, Pixel) | (Pixel, Number) | (Number, Pixel) => Ok(Pixel),
            (a, b) => Err(TexforgeError::type_err(
                format!("Invalid arithmetic operands {:?} and {:?}", a, b),
                Some(span),
            )),
        }
    }

    fn lookup_member_type(&self, ty: &Ty, prop: &str, span: Span) -> Result<Ty, TexforgeError> {
        let p = |name: &str, ty: Ty, optional: bool| FnParamTy {
            name: name.to_string(),
            optional,
            ty,
        };
        let fn_t = |params: Vec<FnParamTy>, ret: Ty| Ty::Function {
            params,
            ret: Box::new(ret),
        };

        match ty {
            Ty::Any => Ok(Ty::Any),
            Ty::String => match prop {
                "length" => Ok(Ty::Number),
                "toUpperCase" | "toLowerCase" | "trim" => Ok(fn_t(vec![], Ty::String)),
                "includes" => Ok(fn_t(vec![p("s", Ty::String, false)], Ty::Bool)),
                "split" => Ok(fn_t(
                    vec![p("sep", Ty::String, false)],
                    Ty::Array(Box::new(Ty::String)),
                )),
                _ => Err(TexforgeError::type_err(
                    format!("Unknown property '{}' on string", prop),
                    Some(span),
                )),
            },
            Ty::Array(inner) => match prop {
                "length" => Ok(Ty::Number),
                "push" => Ok(fn_t(vec![p("item", *inner.clone(), false)], Ty::Number)),
                "pop" => Ok(fn_t(vec![], *inner.clone())),
                "map" => Ok(fn_t(
                    vec![p(
                        "fn",
                        fn_t(
                            vec![
                                p("item", *inner.clone(), false),
                                p("index", Ty::Number, true),
                            ],
                            Ty::Any,
                        ),
                        false,
                    )],
                    Ty::Array(Box::new(Ty::Any)),
                )),
                "filter" => Ok(fn_t(
                    vec![p(
                        "fn",
                        fn_t(
                            vec![
                                p("item", *inner.clone(), false),
                                p("index", Ty::Number, true),
                            ],
                            Ty::Bool,
                        ),
                        false,
                    )],
                    Ty::Array(inner.clone()),
                )),
                "reduce" => Ok(fn_t(
                    vec![
                        p(
                            "fn",
                            fn_t(
                                vec![p("acc", Ty::Any, false), p("item", *inner.clone(), false)],
                                Ty::Any,
                            ),
                            false,
                        ),
                        p("initial", Ty::Any, false),
                    ],
                    Ty::Any,
                )),
                "join" => Ok(fn_t(vec![p("sep", Ty::String, true)], Ty::String)),
                _ => Err(TexforgeError::type_err(
                    format!("Unknown property '{}' on array", prop),
                    Some(span),
                )),
            },
            Ty::Tuple(items) => match prop {
                "length" => Ok(Ty::Number),
                _ => {
                    let _ = items;
                    Err(TexforgeError::type_err(
                        format!("Unknown property '{}' on tuple", prop),
                        Some(span),
                    ))
                }
            },
            Ty::Object(fields) => {
                if let Some(f) = fields.iter().find(|f| f.name == prop) {
                    Ok(f.ty.clone())
                } else {
                    Err(TexforgeError::type_err(
                        format!("Property '{}' does not exist on object", prop),
                        Some(span),
                    ))
                }
            }
            Ty::Pixel => match prop {
                "r" | "g" | "b" | "a" => Ok(Ty::Number),
                "toGray" => Ok(fn_t(vec![], Ty::Number)),
                "toRGB" => Ok(fn_t(vec![], Ty::RGB)),
                "toRGBA" => Ok(fn_t(vec![], Ty::RGBA)),
                "lerp" => Ok(fn_t(
                    vec![p("other", Ty::Pixel, false), p("t", Ty::Number, false)],
                    Ty::Pixel,
                )),
                _ => Err(TexforgeError::type_err(
                    format!("Unknown property '{}' on Pixel", prop),
                    Some(span),
                )),
            },
            Ty::Gray => match prop {
                "toRGB" => Ok(fn_t(vec![], Ty::RGB)),
                "toRGBA" => Ok(fn_t(vec![p("alpha", Ty::Gray, true)], Ty::RGBA)),
                "invert" => Ok(fn_t(vec![], Ty::Gray)),
                "blur" => Ok(fn_t(vec![p("radius", Ty::Number, false)], Ty::Gray)),
                "levels" => Ok(fn_t(
                    vec![
                        p("inMin", Ty::Number, false),
                        p("inMax", Ty::Number, false),
                        p("gamma", Ty::Number, true),
                    ],
                    Ty::Gray,
                )),
                "clamp" => Ok(fn_t(
                    vec![p("min", Ty::Number, true), p("max", Ty::Number, true)],
                    Ty::Gray,
                )),
                _ => Err(TexforgeError::type_err(
                    format!("Unknown property '{}' on Gray", prop),
                    Some(span),
                )),
            },
            Ty::RGB => match prop {
                "r" | "g" | "b" => Ok(Ty::Gray),
                "toGray" => Ok(fn_t(vec![], Ty::Gray)),
                "toRGBA" => Ok(fn_t(vec![p("alpha", Ty::Gray, true)], Ty::RGBA)),
                "invert" => Ok(fn_t(vec![], Ty::RGB)),
                "blur" => Ok(fn_t(vec![p("radius", Ty::Number, false)], Ty::RGB)),
                "levels" => Ok(fn_t(
                    vec![
                        p("inMin", Ty::Number, false),
                        p("inMax", Ty::Number, false),
                        p("gamma", Ty::Number, true),
                    ],
                    Ty::RGB,
                )),
                _ => Err(TexforgeError::type_err(
                    format!("Unknown property '{}' on RGB", prop),
                    Some(span),
                )),
            },
            Ty::RGBA => match prop {
                "r" | "g" | "b" | "a" => Ok(Ty::Gray),
                "toRGB" => Ok(fn_t(vec![], Ty::RGB)),
                "toGray" => Ok(fn_t(vec![], Ty::Gray)),
                "invert" => Ok(fn_t(vec![], Ty::RGBA)),
                "blur" => Ok(fn_t(vec![p("radius", Ty::Number, false)], Ty::RGBA)),
                _ => Err(TexforgeError::type_err(
                    format!("Unknown property '{}' on RGBA", prop),
                    Some(span),
                )),
            },
            Ty::Material => match prop {
                "baseColor" => Ok(Ty::Union(vec![Ty::RGB, Ty::RGBA, Ty::Pixel, Ty::Null])),
                "normal" => Ok(Ty::Union(vec![Ty::RGB, Ty::Null])),
                "roughness" | "metallic" | "height" | "ambientOcclusion" | "ao" | "opacity" => {
                    Ok(Ty::Union(vec![Ty::Gray, Ty::Null]))
                }
                "emissive" => Ok(Ty::Union(vec![Ty::RGB, Ty::RGBA, Ty::Pixel, Ty::Null])),
                "extra" => Ok(Ty::Any),
                "with" => Ok(fn_t(vec![p("layers", Ty::Any, false)], Ty::Material)),
                _ => Err(TexforgeError::type_err(
                    format!("Unknown property '{}' on Material", prop),
                    Some(span),
                )),
            },
            Ty::Class(cid, args) => {
                if let Some((owner, f)) = self.lookup_class_field_in(cid, args, prop) {
                    if f.is_static {
                        return Err(TexforgeError::type_err(
                            format!("Static member '{}' must be accessed on the class", prop),
                            Some(span),
                        ));
                    }
                    self.check_visibility(&owner, f.visibility, prop, span)?;
                    Ok(f.ty)
                } else if let Some((owner, g)) = self.lookup_class_getter_in(cid, args, prop) {
                    if g.is_static {
                        return Err(TexforgeError::type_err(
                            format!("Static member '{}' must be accessed on the class", prop),
                            Some(span),
                        ));
                    }
                    self.check_visibility(&owner, g.visibility, prop, span)?;
                    Ok(g.ty)
                } else if let Some((owner, m)) = self.lookup_class_method_in(cid, args, prop) {
                    if m.is_static {
                        return Err(TexforgeError::type_err(
                            format!("Static member '{}' must be accessed on the class", prop),
                            Some(span),
                        ));
                    }
                    self.check_visibility(&owner, m.visibility, prop, span)?;
                    Ok(Ty::Function {
                        params: m.params,
                        ret: Box::new(m.ret),
                    })
                } else {
                    let cname = self
                        .classes
                        .get(cid)
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| cid.to_string());
                    Err(TexforgeError::type_err(
                        format!("Class '{}' has no member '{}'", cname, prop),
                        Some(span),
                    ))
                }
            }
            Ty::ClassCtor(cid) => {
                let args: Vec<Ty> = self
                    .classes
                    .get(cid)
                    .map(|c| {
                        c.type_params
                            .iter()
                            .map(|p| Ty::TypeParam(p.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some((owner, f)) = self.lookup_class_field_in(cid, &args, prop) {
                    if !f.is_static {
                        return Err(TexforgeError::type_err(
                            format!("Instance member '{}' must be accessed on an instance", prop),
                            Some(span),
                        ));
                    }
                    self.check_visibility(&owner, f.visibility, prop, span)?;
                    Ok(f.ty)
                } else if let Some((owner, g)) = self.lookup_class_getter_in(cid, &args, prop) {
                    if !g.is_static {
                        return Err(TexforgeError::type_err(
                            format!("Instance member '{}' must be accessed on an instance", prop),
                            Some(span),
                        ));
                    }
                    self.check_visibility(&owner, g.visibility, prop, span)?;
                    Ok(g.ty)
                } else if let Some((owner, m)) = self.lookup_class_method_in(cid, &args, prop) {
                    if !m.is_static {
                        return Err(TexforgeError::type_err(
                            format!("Instance member '{}' must be accessed on an instance", prop),
                            Some(span),
                        ));
                    }
                    self.check_visibility(&owner, m.visibility, prop, span)?;
                    Ok(Ty::Function {
                        params: m.params,
                        ret: Box::new(m.ret),
                    })
                } else {
                    let cname = self
                        .classes
                        .get(cid)
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| cid.to_string());
                    Err(TexforgeError::type_err(
                        format!("Class '{}' has no static member '{}'", cname, prop),
                        Some(span),
                    ))
                }
            }
            Ty::Interface(iname, iargs) => {
                self.lookup_interface_member_in(iname, iargs, prop, span)
            }
            other => Err(TexforgeError::type_err(
                format!("Cannot access property '{}' on {:?}", prop, other),
                Some(span),
            )),
        }
    }

    fn lookup_interface_member_in(
        &self,
        iname: &str,
        iargs: &[Ty],
        prop: &str,
        span: Span,
    ) -> Result<Ty, TexforgeError> {
        let info = self.interfaces.get(iname).ok_or_else(|| {
            TexforgeError::type_err(format!("Unknown interface '{}'", iname), Some(span))
        })?;
        let subs = self.interface_subs(iname, iargs);
        if let Some((_, fty)) = info.fields.get(prop) {
            return Ok(Self::substitute_type(fty, &subs));
        }
        if let Some((params, ret)) = info.methods.get(prop) {
            return Ok(Ty::Function {
                params: params
                    .iter()
                    .map(|p| FnParamTy {
                        name: p.name.clone(),
                        optional: p.optional,
                        ty: Self::substitute_type(&p.ty, &subs),
                    })
                    .collect(),
                ret: Box::new(Self::substitute_type(ret, &subs)),
            });
        }
        for (parent, pargs) in &info.extends {
            let mapped: Vec<Ty> = pargs
                .iter()
                .map(|a| Self::substitute_type(a, &subs))
                .collect();
            if let Ok(t) = self.lookup_interface_member_in(parent, &mapped, prop, span) {
                return Ok(t);
            }
        }
        Err(TexforgeError::type_err(
            format!("Interface '{}' has no member '{}'", info.name, prop),
            Some(span),
        ))
    }

    fn is_assignable(&self, src: &Ty, dst: &Ty) -> bool {
        if matches!(src, Ty::Any) || matches!(dst, Ty::Any) {
            return true;
        }
        if src == dst {
            return true;
        }
        if let Ty::Union(dst_variants) = dst {
            if let Ty::Union(src_variants) = src {
                return src_variants
                    .iter()
                    .all(|sv| dst_variants.iter().any(|dv| self.is_assignable(sv, dv)));
            }
            return dst_variants.iter().any(|dv| self.is_assignable(src, dv));
        }
        if let Ty::Union(src_variants) = src {
            return src_variants.iter().all(|sv| self.is_assignable(sv, dst));
        }
        match (src, dst) {
            (Ty::Array(sa), Ty::Array(da)) => self.is_assignable(sa, da),
            (Ty::Tuple(st), Ty::Tuple(dt)) => {
                st.len() == dt.len()
                    && st
                        .iter()
                        .zip(dt.iter())
                        .all(|(s, d)| self.is_assignable(s, d))
            }
            (Ty::Tuple(st), Ty::Array(da)) => st.iter().all(|s| self.is_assignable(s, da)),
            (Ty::Object(sf), Ty::Object(df)) => df.iter().all(|d| {
                if let Some(s) = sf.iter().find(|f| f.name == d.name) {
                    self.is_assignable(&s.ty, &d.ty)
                } else {
                    d.optional
                }
            }),
            (Ty::Object(_), Ty::Material) => true,
            (Ty::Class(sc, sa), Ty::Class(dc, da)) => self.class_assignable(sc, sa, dc, da),
            (Ty::ClassCtor(sc), Ty::ClassCtor(dc)) => self.is_subclass(sc, dc),
            (Ty::Class(sc, sargs), Ty::Interface(di, diargs)) => {
                self.class_implements_iface(sc, sargs, di, diargs)
            }
            (Ty::Object(sf), Ty::Interface(di, diargs)) => {
                self.object_matches_iface(sf, di, diargs)
            }
            (
                Ty::Function {
                    params: sp,
                    ret: sr,
                },
                Ty::Function {
                    params: dp,
                    ret: dr,
                },
            ) => {
                if sp.len() > dp.len() && sp[dp.len()..].iter().any(|p| !p.optional) {
                    return false;
                }
                self.is_assignable(sr, dr)
                    && sp
                        .iter()
                        .zip(dp.iter())
                        .all(|(s, d)| self.is_assignable(&d.ty, &s.ty))
            }
            _ => false,
        }
    }

    fn class_assignable(&self, sub: &str, sub_args: &[Ty], sup: &str, sup_args: &[Ty]) -> bool {
        let mut cur = Some((sub.to_string(), sub_args.to_vec()));
        while let Some((cid, cargs)) = cur {
            if cid == sup {
                return cargs.len() == sup_args.len()
                    && cargs
                        .iter()
                        .zip(sup_args.iter())
                        .all(|(a, b)| self.is_assignable(a, b));
            }
            let Some(info) = self.classes.get(&cid) else {
                return false;
            };
            let Some((bid, bargs)) = &info.extends else {
                return false;
            };
            let subs = self.class_subs(&cid, &cargs);
            let mapped: Vec<Ty> = bargs
                .iter()
                .map(|a| Self::substitute_type(a, &subs))
                .collect();
            cur = Some((bid.clone(), mapped));
        }
        false
    }

    fn is_subclass(&self, sub: &str, sup: &str) -> bool {
        let mut cur = Some(sub.to_string());
        while let Some(c) = cur {
            if c == sup {
                return true;
            }
            cur = self
                .classes
                .get(&c)
                .and_then(|i| i.extends.as_ref().map(|(b, _)| b.clone()));
        }
        false
    }

    fn class_implements_iface(
        &self,
        cname: &str,
        class_args: &[Ty],
        iname: &str,
        iargs: &[Ty],
    ) -> bool {
        self.verify_class_implements(cname, class_args, iname, iargs, Span::default())
            .is_ok()
    }

    fn object_matches_iface(&self, fields: &[ObjFieldTy], iname: &str, iargs: &[Ty]) -> bool {
        let Some(info) = self.interfaces.get(iname) else {
            return false;
        };
        let subs = self.interface_subs(iname, iargs);
        for (fname, (optional, fty)) in &info.fields {
            let expected = Self::substitute_type(fty, &subs);
            if let Some(sf) = fields.iter().find(|f| &f.name == fname) {
                if !self.is_assignable(&sf.ty, &expected) {
                    return false;
                }
            } else if !optional {
                return false;
            }
        }
        for (mname, (iparams, iret)) in &info.methods {
            let Some(sf) = fields.iter().find(|f| &f.name == mname) else {
                return false;
            };
            let expected_ret = Self::substitute_type(iret, &subs);
            let expected = Ty::Function {
                params: iparams
                    .iter()
                    .map(|p| FnParamTy {
                        name: p.name.clone(),
                        optional: p.optional,
                        ty: Self::substitute_type(&p.ty, &subs),
                    })
                    .collect(),
                ret: Box::new(expected_ret),
            };
            if !self.is_assignable(&sf.ty, &expected) {
                return false;
            }
        }
        info.extends.iter().all(|(parent, pargs)| {
            let mapped: Vec<Ty> = pargs
                .iter()
                .map(|a| Self::substitute_type(a, &subs))
                .collect();
            self.object_matches_iface(fields, parent, &mapped)
        })
    }
}

fn merge_dep_exports(
    target: &mut ModuleTypeExports,
    dep: &ModuleTypeExports,
    skip_default: bool,
    rename: Option<(&str, &str)>,
) -> bool {
    let map_name = |name: &str| -> Option<String> {
        match rename {
            Some((exported, imported)) => {
                if name == imported {
                    Some(exported.to_string())
                } else {
                    None
                }
            }
            None => {
                if skip_default && name == "default" {
                    None
                } else {
                    Some(name.to_string())
                }
            }
        }
    };
    let mut found = false;
    for (name, ty) in &dep.values {
        if let Some(target_name) = map_name(name) {
            target.values.insert(target_name, ty.clone());
            found = true;
        }
    }
    for (name, id) in &dep.classes {
        if let Some(target_name) = map_name(name) {
            target.classes.insert(target_name, id.clone());
            found = true;
        }
    }
    for (name, id) in &dep.interfaces {
        if let Some(target_name) = map_name(name) {
            target.interfaces.insert(target_name, id.clone());
            found = true;
        }
    }
    for (name, ty) in &dep.types {
        if let Some(target_name) = map_name(name) {
            target.types.insert(target_name, ty.clone());
            found = true;
        }
    }
    found
}
