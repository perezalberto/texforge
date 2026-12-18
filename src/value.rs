use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use crate::ast::{Expr, MethodKind, Param, Stmt, Visibility};
use crate::span::TexforgeError;
use crate::texture::{GrayTex, MaterialValue, PixelValue, RgbTex, RgbaTex};

pub type EnvRef = Rc<RefCell<Env>>;

#[derive(Debug, Default)]
pub struct Env {
    pub parent: Option<EnvRef>,
    pub vars: HashMap<String, Binding>,
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub is_const: bool,
    pub value: Value,
}

impl Env {
    pub fn new_root() -> EnvRef {
        Rc::new(RefCell::new(Self::default()))
    }

    pub fn child(parent: EnvRef) -> EnvRef {
        Rc::new(RefCell::new(Self {
            parent: Some(parent),
            vars: HashMap::new(),
        }))
    }

    pub fn define(&mut self, name: String, value: Value, is_const: bool) {
        self.vars.insert(name, Binding { is_const, value });
    }

    pub fn get(&self, name: &str) -> Option<Value> {
        if let Some(b) = self.vars.get(name) {
            // Imported bindings are live aliases to the exporting module's env.
            if let Value::ModuleBinding { env, name } = &b.value {
                return env.borrow().get(name);
            }
            return Some(b.value.clone());
        }
        if let Some(p) = &self.parent {
            return p.borrow().get(name);
        }
        None
    }

    pub fn assign(&mut self, name: &str, value: Value) -> Result<(), TexforgeError> {
        if let Some(b) = self.vars.get_mut(name) {
            if b.is_const {
                return Err(TexforgeError::runtime(
                    format!("Cannot reassign const variable '{}'", name),
                    None,
                ));
            }
            b.value = value;
            return Ok(());
        }
        if let Some(p) = &self.parent {
            return p.borrow_mut().assign(name, value);
        }
        Err(TexforgeError::runtime(
            format!("Undefined variable '{}'", name),
            None,
        ))
    }
}

#[derive(Clone)]
pub struct FnValue {
    pub name: String,
    pub params: Vec<Param>,
    pub body: Vec<Stmt>,
    pub env: EnvRef,
}

impl fmt::Debug for FnValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<fn {}>", self.name)
    }
}

#[derive(Debug, Clone)]
pub struct FieldDef {
    pub name: String,
    pub init: Option<Expr>,
    pub is_readonly: bool,
    pub visibility: Visibility,
}

#[derive(Clone)]
pub struct MethodDef {
    pub name: String,
    pub params: Vec<Param>,
    pub body: Option<Vec<Stmt>>,
    pub visibility: Visibility,
    pub is_static: bool,
    pub is_abstract: bool,
    pub kind: MethodKind,
}

impl fmt::Debug for MethodDef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<method {}>", self.name)
    }
}

#[derive(Clone)]
pub struct ClassDef {
    pub name: String,
    pub extends: Vec<Rc<ClassDef>>,
    pub is_abstract: bool,
    pub fields: Vec<FieldDef>,
    pub constructor: Option<(Visibility, Vec<Param>, Vec<Stmt>)>,
    pub methods: HashMap<String, MethodDef>,
    pub static_fields: Vec<FieldDef>,
    pub static_values: RefCell<HashMap<String, Value>>,
    pub static_methods: HashMap<String, MethodDef>,
    pub getters: HashMap<String, MethodDef>,
    pub setters: HashMap<String, MethodDef>,
    pub static_getters: HashMap<String, MethodDef>,
    pub static_setters: HashMap<String, MethodDef>,
    pub env: EnvRef,
}

impl fmt::Debug for ClassDef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<class {}>", self.name)
    }
}

#[derive(Debug, Clone)]
pub struct InstanceValue {
    pub class: Rc<ClassDef>,
    pub fields: HashMap<String, Value>,
}

#[derive(Clone)]
pub enum Value {
    Number(f64),
    String(String),
    Bool(bool),
    Null,
    Array(Rc<RefCell<Vec<Value>>>),
    Object(Rc<RefCell<HashMap<String, Value>>>),
    Function(Rc<FnValue>),
    BoundMethod {
        receiver: Rc<RefCell<InstanceValue>>,
        class_def: Rc<ClassDef>,
        method_name: String,
    },
    BoundStaticMethod {
        class_def: Rc<ClassDef>,
        method_name: String,
    },
    NativeFn {
        name: String,
        func: fn(&mut crate::interp::Interpreter, Vec<Value>) -> Result<Value, TexforgeError>,
    },
    NativeMethod {
        receiver: Box<Value>,
        name: String,
    },
    Class(Rc<ClassDef>),
    Instance(Rc<RefCell<InstanceValue>>),
    Pixel(PixelValue),
    Gray(GrayTex),
    RGB(RgbTex),
    RGBA(RgbaTex),
    Material(Rc<MaterialValue>),
    /// Live reference to a binding in another module's environment.
    ModuleBinding {
        env: EnvRef,
        name: String,
    },
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Number(n) => write!(f, "{}", n),
            Value::String(s) => write!(f, "{:?}", s),
            Value::Bool(b) => write!(f, "{}", b),
            Value::Null => write!(f, "null"),
            Value::Array(a) => write!(f, "{:?}", a.borrow()),
            Value::Object(o) => write!(f, "{:?}", o.borrow()),
            Value::Function(fun) => write!(f, "<fn {}>", fun.name),
            Value::BoundMethod { method_name, .. } => write!(f, "<method {}>", method_name),
            Value::BoundStaticMethod { method_name, .. } => {
                write!(f, "<static method {}>", method_name)
            }
            Value::NativeFn { name, .. } => write!(f, "<native fn {}>", name),
            Value::NativeMethod { name, .. } => write!(f, "<native method {}>", name),
            Value::Class(c) => write!(f, "<class {}>", c.name),
            Value::Instance(i) => write!(f, "<instance {}>", i.borrow().class.name),
            Value::Pixel(p) => write!(f, "Pixel({}, {}, {}, {})", p.r, p.g, p.b, p.a),
            Value::Gray(_) => write!(f, "<Gray>"),
            Value::RGB(_) => write!(f, "<RGB>"),
            Value::RGBA(_) => write!(f, "<RGBA>"),
            Value::Material(_) => write!(f, "<Material>"),
            Value::ModuleBinding { name, .. } => write!(f, "<import {}>", name),
        }
    }
}

impl Value {
    pub fn display_str(&self) -> String {
        match self {
            Value::Number(n) => {
                if (n - n.round()).abs() < 1e-12 && n.abs() < 1e15 {
                    format!("{}", n.round() as i64)
                } else {
                    format!("{}", n)
                }
            }
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Null => "null".to_string(),
            Value::Array(arr) => {
                let items: Vec<String> = arr.borrow().iter().map(|v| v.display_str()).collect();
                format!("[{}]", items.join(", "))
            }
            Value::Object(obj) => {
                let pairs: Vec<String> = obj
                    .borrow()
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k, v.display_str()))
                    .collect();
                format!("{{ {} }}", pairs.join(", "))
            }
            Value::Pixel(p) => format!("Pixel({:.3}, {:.3}, {:.3}, {:.3})", p.r, p.g, p.b, p.a),
            other => format!("{:?}", other),
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Null => false,
            Value::Number(n) => *n != 0.0 && !n.is_nan(),
            Value::String(s) => !s.is_empty(),
            _ => true,
        }
    }

    pub fn as_number(&self) -> Result<f64, TexforgeError> {
        match self {
            Value::Number(n) => Ok(*n),
            other => Err(TexforgeError::runtime(
                format!("Expected number, got {:?}", other),
                None,
            )),
        }
    }

    pub fn as_string(&self) -> Result<String, TexforgeError> {
        match self {
            Value::String(s) => Ok(s.clone()),
            other => Err(TexforgeError::runtime(
                format!("Expected string, got {:?}", other),
                None,
            )),
        }
    }
}
