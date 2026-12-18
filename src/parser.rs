use crate::ast::*;
use crate::lexer::{Token, TokenKind};
use crate::span::{Span, TexforgeError};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    pub fn parse_program(&mut self) -> Result<Program, TexforgeError> {
        let mut stmts = Vec::new();
        while !self.at_eof() {
            stmts.push(self.parse_stmt()?);
        }
        Ok(Program {
            stmts,
            loaded: None,
        })
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    fn peek_at(&self, offset: usize) -> &Token {
        let idx = (self.pos + offset).min(self.tokens.len() - 1);
        &self.tokens[idx]
    }

    fn prev_span(&self) -> Span {
        if self.pos > 0 {
            self.tokens[self.pos - 1].span
        } else {
            Span::new(1, 1)
        }
    }

    fn at_eof(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Eof)
    }

    fn advance(&mut self) -> &Token {
        let idx = self.pos.min(self.tokens.len() - 1);
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        &self.tokens[idx]
    }

    fn eat(&mut self, expected: &TokenKind) -> bool {
        if self.peek_kind() == expected {
            self.advance();
            true
        } else {
            false
        }
    }

    fn eat_semi(&mut self) {
        while self.eat(&TokenKind::Semicolon) {}
    }

    fn expect(&mut self, expected: &TokenKind, msg: &str) -> Result<Token, TexforgeError> {
        if self.peek_kind() == expected {
            Ok(self.advance().clone())
        } else {
            Err(TexforgeError::parse(
                format!("{} (found {:?})", msg, self.peek_kind()),
                self.peek().span,
            ))
        }
    }

    fn expect_ident(&mut self, msg: &str) -> Result<String, TexforgeError> {
        match self.peek_kind().clone() {
            TokenKind::Ident(name) => {
                self.advance();
                Ok(name)
            }
            other => Err(TexforgeError::parse(
                format!("{} (found {:?})", msg, other),
                self.peek().span,
            )),
        }
    }

    fn expect_prop_name(&mut self) -> Result<String, TexforgeError> {
        match self.peek_kind().clone() {
            TokenKind::Ident(s) => {
                self.advance();
                Ok(s)
            }
            TokenKind::String(s) => {
                self.advance();
                Ok(s)
            }
            TokenKind::Type => {
                self.advance();
                Ok("type".to_string())
            }
            other => Err(TexforgeError::parse(
                format!("Expected property name (found {:?})", other),
                self.peek().span,
            )),
        }
    }

    fn parse_stmt(&mut self) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        if matches!(self.peek_kind(), TokenKind::Ident(name) if name == "abstract")
            && matches!(self.peek_at(1).kind, TokenKind::Class)
        {
            return self.parse_class_decl();
        }
        match self.peek_kind() {
            TokenKind::Let | TokenKind::Const => self.parse_var_decl(true),
            TokenKind::Function => self.parse_fn_decl(),
            TokenKind::Interface => self.parse_interface_decl(),
            TokenKind::Class => self.parse_class_decl(),
            TokenKind::Type => self.parse_type_alias(),
            TokenKind::Import => self.parse_import_stmt(),
            TokenKind::Export => self.parse_export_stmt(),
            TokenKind::If => self.parse_if_stmt(),
            TokenKind::While => self.parse_while_stmt(),
            TokenKind::For => self.parse_for_stmt(),
            TokenKind::Return => {
                self.advance();
                let val = if matches!(
                    self.peek_kind(),
                    TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof
                ) || self.peek().span.line != span.line
                {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.eat_semi();
                Ok(Stmt {
                    kind: StmtKind::Return(val),
                    span,
                })
            }
            TokenKind::Break => {
                self.advance();
                self.eat_semi();
                Ok(Stmt {
                    kind: StmtKind::Break,
                    span,
                })
            }
            TokenKind::Continue => {
                self.advance();
                self.eat_semi();
                Ok(Stmt {
                    kind: StmtKind::Continue,
                    span,
                })
            }
            TokenKind::LBrace => {
                let stmts = self.parse_block()?;
                Ok(Stmt {
                    kind: StmtKind::Block(stmts),
                    span,
                })
            }
            _ => {
                let expr = self.parse_expr()?;
                self.eat_semi();
                Ok(Stmt {
                    kind: StmtKind::ExprStmt(expr),
                    span,
                })
            }
        }
    }

    fn eat_contextual(&mut self, word: &str) -> bool {
        if matches!(self.peek_kind(), TokenKind::Ident(name) if name == word) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect_contextual(&mut self, word: &str) -> Result<(), TexforgeError> {
        if self.eat_contextual(word) {
            Ok(())
        } else {
            Err(TexforgeError::parse(
                format!("Expected '{}' (found {:?})", word, self.peek_kind()),
                self.peek().span,
            ))
        }
    }

    fn parse_named_imports(&mut self) -> Result<Vec<(String, String)>, TexforgeError> {
        self.expect(&TokenKind::LBrace, "Expected '{'")?;
        let mut items = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let imported = self.expect_ident("Expected imported name")?;
            let local = if self.eat_contextual("as") {
                self.expect_ident("Expected local alias after 'as'")?
            } else {
                imported.clone()
            };
            items.push((imported, local));
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace, "Expected '}' after import list")?;
        Ok(items)
    }

    fn parse_import_stmt(&mut self) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::Import, "Expected 'import'")?;
        let mut default = None;
        let mut namespace = None;
        let mut named = Vec::new();

        if matches!(self.peek_kind(), TokenKind::String(_)) {
            // Side-effect import: `import "./module.tfg";`
            let source = match self.peek_kind().clone() {
                TokenKind::String(s) => {
                    self.advance();
                    s
                }
                _ => unreachable!(),
            };
            self.eat_semi();
            return Ok(Stmt {
                kind: StmtKind::Import {
                    default,
                    namespace,
                    named,
                    source,
                },
                span,
            });
        } else if matches!(self.peek_kind(), TokenKind::LBrace) {
            named = self.parse_named_imports()?;
        } else if self.eat(&TokenKind::Star) {
            self.expect_contextual("as")?;
            namespace = Some(self.expect_ident("Expected namespace name after 'as'")?);
        } else if let TokenKind::Ident(name) = self.peek_kind().clone() {
            self.advance();
            default = Some(name);
            if self.eat(&TokenKind::Comma) {
                if matches!(self.peek_kind(), TokenKind::LBrace) {
                    named = self.parse_named_imports()?;
                } else if self.eat(&TokenKind::Star) {
                    self.expect_contextual("as")?;
                    namespace = Some(self.expect_ident("Expected namespace name after 'as'")?);
                } else {
                    return Err(TexforgeError::parse(
                        "Expected named or namespace imports after ','",
                        self.peek().span,
                    ));
                }
            }
        } else {
            return Err(TexforgeError::parse(
                "Expected import bindings after 'import'",
                self.peek().span,
            ));
        }

        self.expect_contextual("from")?;
        let source = match self.peek_kind().clone() {
            TokenKind::String(s) => {
                self.advance();
                s
            }
            other => {
                return Err(TexforgeError::parse(
                    format!(
                        "Expected module path string after 'from' (found {:?})",
                        other
                    ),
                    self.peek().span,
                ));
            }
        };
        self.eat_semi();
        Ok(Stmt {
            kind: StmtKind::Import {
                default,
                namespace,
                named,
                source,
            },
            span,
        })
    }

    fn parse_export_stmt(&mut self) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::Export, "Expected 'export'")?;

        if self.eat_contextual("default") {
            if matches!(self.peek_kind(), TokenKind::Function) {
                let decl = self.parse_fn_decl_maybe_anonymous()?;
                return Ok(Stmt {
                    kind: StmtKind::ExportDefaultDecl(Box::new(decl)),
                    span,
                });
            }
            if matches!(self.peek_kind(), TokenKind::Class)
                || (matches!(self.peek_kind(), TokenKind::Ident(name) if name == "abstract")
                    && matches!(self.peek_at(1).kind, TokenKind::Class))
            {
                let decl = self.parse_class_decl_maybe_anonymous()?;
                return Ok(Stmt {
                    kind: StmtKind::ExportDefaultDecl(Box::new(decl)),
                    span,
                });
            }
            let expr = self.parse_expr()?;
            self.eat_semi();
            return Ok(Stmt {
                kind: StmtKind::ExportDefault(expr),
                span,
            });
        }

        if self.eat(&TokenKind::Star) {
            let alias = if self.eat_contextual("as") {
                Some(self.expect_ident("Expected namespace name after 'as'")?)
            } else {
                None
            };
            self.expect_contextual("from")?;
            let source = match self.peek_kind().clone() {
                TokenKind::String(s) => {
                    self.advance();
                    s
                }
                other => {
                    return Err(TexforgeError::parse(
                        format!(
                            "Expected module path string after 'from' (found {:?})",
                            other
                        ),
                        self.peek().span,
                    ));
                }
            };
            self.eat_semi();
            return Ok(Stmt {
                kind: StmtKind::ExportAll { alias, source },
                span,
            });
        }

        if matches!(self.peek_kind(), TokenKind::LBrace) {
            self.advance();
            let mut items = Vec::new();
            while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
                let local = self.expect_ident("Expected exported binding name")?;
                let exported = if self.eat_contextual("as") {
                    self.expect_ident("Expected export alias after 'as'")?
                } else {
                    local.clone()
                };
                items.push((local, exported));
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::RBrace, "Expected '}' after export list")?;
            if self.eat_contextual("from") {
                let source = match self.peek_kind().clone() {
                    TokenKind::String(s) => {
                        self.advance();
                        s
                    }
                    other => {
                        return Err(TexforgeError::parse(
                            format!(
                                "Expected module path string after 'from' (found {:?})",
                                other
                            ),
                            self.peek().span,
                        ));
                    }
                };
                self.eat_semi();
                return Ok(Stmt {
                    kind: StmtKind::ExportNamedFrom { items, source },
                    span,
                });
            }
            self.eat_semi();
            return Ok(Stmt {
                kind: StmtKind::ExportNamed(items),
                span,
            });
        }

        let inner = self.parse_stmt()?;
        Ok(Stmt {
            kind: StmtKind::Export(Box::new(inner)),
            span,
        })
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, TexforgeError> {
        self.expect(&TokenKind::LBrace, "Expected '{'")?;
        let mut stmts = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            stmts.push(self.parse_stmt()?);
        }
        self.expect(&TokenKind::RBrace, "Expected '}'")?;
        Ok(stmts)
    }

    fn parse_var_decl(&mut self, consume_semi: bool) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        let is_const = match self.advance().kind {
            TokenKind::Const => true,
            TokenKind::Let => false,
            _ => unreachable!(),
        };
        let name = self.expect_ident("Expected variable name")?;
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let init = if self.eat(&TokenKind::Assign) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        if consume_semi {
            self.eat_semi();
        }
        Ok(Stmt {
            kind: StmtKind::VarDecl {
                is_const,
                name,
                ty,
                init,
            },
            span,
        })
    }

    fn parse_fn_decl(&mut self) -> Result<Stmt, TexforgeError> {
        self.parse_fn_decl_maybe_anonymous_named(false)
    }

    fn parse_fn_decl_maybe_anonymous(&mut self) -> Result<Stmt, TexforgeError> {
        self.parse_fn_decl_maybe_anonymous_named(true)
    }

    fn parse_fn_decl_maybe_anonymous_named(
        &mut self,
        allow_anonymous: bool,
    ) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::Function, "Expected 'function'")?;
        let name = if allow_anonymous && matches!(self.peek_kind(), TokenKind::LParen) {
            format!("__default_function_{}_{}", span.line, span.col)
        } else {
            self.expect_ident("Expected function name")?
        };
        let params = self.parse_param_list()?;
        let ret_type = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let body = self.parse_block()?;
        Ok(Stmt {
            kind: StmtKind::FnDecl {
                name,
                params,
                ret_type,
                body,
            },
            span,
        })
    }

    fn parse_param_list(&mut self) -> Result<Vec<Param>, TexforgeError> {
        self.expect(&TokenKind::LParen, "Expected '('")?;
        let mut params = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            let span = self.peek().span;
            let name = self.expect_ident("Expected parameter name")?;
            let optional = self.eat(&TokenKind::Question);
            let ty = if self.eat(&TokenKind::Colon) {
                Some(self.parse_type()?)
            } else {
                None
            };
            let default = if self.eat(&TokenKind::Assign) {
                Some(self.parse_expr()?)
            } else {
                None
            };
            params.push(Param {
                name,
                optional,
                ty,
                default,
                span,
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "Expected ')'")?;
        Ok(params)
    }

    fn parse_type_params(&mut self) -> Result<Vec<String>, TexforgeError> {
        if !self.eat(&TokenKind::Lt) {
            return Ok(Vec::new());
        }
        let mut params = Vec::new();
        loop {
            params.push(self.expect_ident("Expected type parameter name")?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::Gt, "Expected '>' after type parameters")?;
        Ok(params)
    }

    fn parse_type_args_after_lt(&mut self) -> Result<Vec<TypeExpr>, TexforgeError> {
        let mut args = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::Gt | TokenKind::Eof) {
            args.push(self.parse_type()?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::Gt, "Expected '>' after type arguments")?;
        Ok(args)
    }

    fn parse_type_args(&mut self) -> Result<Vec<TypeExpr>, TexforgeError> {
        self.expect(&TokenKind::Lt, "Expected '<'")?;
        self.parse_type_args_after_lt()
    }

    fn parse_interface_decl(&mut self) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::Interface, "Expected 'interface'")?;
        let name = self.expect_ident("Expected interface name")?;
        let type_params = self.parse_type_params()?;
        let mut extends = Vec::new();
        if self.eat(&TokenKind::Extends) {
            loop {
                extends.push(self.parse_type()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::LBrace, "Expected '{'")?;
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let member_span = self.peek().span;
            let member_name = self.expect_prop_name()?;
            if matches!(self.peek_kind(), TokenKind::LParen) {
                let params = self.parse_param_list()?;
                let ret_type = if self.eat(&TokenKind::Colon) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                methods.push(InterfaceMethod {
                    name: member_name,
                    params,
                    ret_type,
                    span: member_span,
                });
            } else {
                let optional = self.eat(&TokenKind::Question);
                self.expect(&TokenKind::Colon, "Expected ':' in interface field")?;
                let ty = self.parse_type()?;
                fields.push(InterfaceField {
                    name: member_name,
                    optional,
                    ty,
                    span: member_span,
                });
            }
            if !self.eat(&TokenKind::Semicolon) {
                self.eat(&TokenKind::Comma);
            }
        }
        self.expect(&TokenKind::RBrace, "Expected '}'")?;
        Ok(Stmt {
            kind: StmtKind::InterfaceDecl {
                name,
                type_params,
                extends,
                fields,
                methods,
            },
            span,
        })
    }

    fn parse_class_decl(&mut self) -> Result<Stmt, TexforgeError> {
        self.parse_class_decl_maybe_anonymous_named(false)
    }

    fn parse_class_decl_maybe_anonymous(&mut self) -> Result<Stmt, TexforgeError> {
        self.parse_class_decl_maybe_anonymous_named(true)
    }

    fn parse_class_decl_maybe_anonymous_named(
        &mut self,
        allow_anonymous: bool,
    ) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        let is_abstract = self.eat_contextual("abstract");
        self.expect(&TokenKind::Class, "Expected 'class'")?;
        let name = if allow_anonymous && !matches!(self.peek_kind(), TokenKind::Ident(_)) {
            format!("__default_class_{}_{}", span.line, span.col)
        } else {
            self.expect_ident("Expected class name")?
        };
        let type_params = self.parse_type_params()?;
        let mut extends = Vec::new();
        if self.eat(&TokenKind::Extends) {
            loop {
                extends.push(self.parse_type()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        let mut implements = Vec::new();
        if self.eat(&TokenKind::Implements) {
            loop {
                implements.push(self.parse_type()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::LBrace, "Expected '{'")?;
        let mut fields = Vec::new();
        let mut constructor = None;
        let mut methods = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let member_span = self.peek().span;
            let mut visibility = Visibility::Public;
            let mut is_static = false;
            let mut is_readonly = false;
            let mut is_abstract_member = false;
            loop {
                if self.eat_contextual("public") {
                    visibility = Visibility::Public;
                } else if self.eat_contextual("private") {
                    visibility = Visibility::Private;
                } else if self.eat_contextual("protected") {
                    visibility = Visibility::Protected;
                } else if self.eat_contextual("static") {
                    is_static = true;
                } else if self.eat_contextual("readonly") {
                    is_readonly = true;
                } else if self.eat_contextual("abstract") {
                    is_abstract_member = true;
                } else {
                    break;
                }
            }

            if self.eat(&TokenKind::Constructor) {
                if is_static || is_readonly || is_abstract_member {
                    return Err(TexforgeError::parse(
                        "Constructor cannot be static, readonly, or abstract",
                        member_span,
                    ));
                }
                let params = self.parse_param_list()?;
                let body = self.parse_block()?;
                constructor = Some(ConstructorDecl {
                    visibility,
                    params,
                    body,
                    span: member_span,
                });
                continue;
            }

            let mut kind = MethodKind::Method;
            if matches!(self.peek_kind(), TokenKind::Ident(n) if n == "get")
                && matches!(self.peek_at(1).kind, TokenKind::Ident(_))
            {
                self.advance();
                kind = MethodKind::Getter;
            } else if matches!(self.peek_kind(), TokenKind::Ident(n) if n == "set")
                && matches!(self.peek_at(1).kind, TokenKind::Ident(_))
            {
                self.advance();
                kind = MethodKind::Setter;
            }
            let member_name = self.expect_prop_name()?;
            if matches!(self.peek_kind(), TokenKind::LParen) {
                let params = self.parse_param_list()?;
                let ret_type = if self.eat(&TokenKind::Colon) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                let body = if is_abstract_member {
                    self.eat_semi();
                    None
                } else {
                    Some(self.parse_block()?)
                };
                methods.push(ClassMethod {
                    name: member_name,
                    visibility,
                    is_static,
                    is_abstract: is_abstract_member,
                    kind,
                    params,
                    ret_type,
                    body,
                    span: member_span,
                });
            } else {
                if is_abstract_member || kind != MethodKind::Method {
                    return Err(TexforgeError::parse(
                        "Fields cannot be abstract or use get/set",
                        member_span,
                    ));
                }
                let _optional = self.eat(&TokenKind::Question);
                let ty = if self.eat(&TokenKind::Colon) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                let init = if self.eat(&TokenKind::Assign) {
                    Some(self.parse_expr()?)
                } else {
                    None
                };
                self.eat_semi();
                fields.push(ClassField {
                    name: member_name,
                    visibility,
                    is_static,
                    is_readonly,
                    ty,
                    init,
                    span: member_span,
                });
            }
        }
        self.expect(&TokenKind::RBrace, "Expected '}'")?;
        Ok(Stmt {
            kind: StmtKind::ClassDecl {
                name,
                type_params,
                is_abstract,
                extends,
                implements,
                fields,
                constructor,
                methods,
            },
            span,
        })
    }

    fn parse_type_alias(&mut self) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::Type, "Expected 'type'")?;
        let name = self.expect_ident("Expected type alias name")?;
        let type_params = self.parse_type_params()?;
        self.expect(&TokenKind::Assign, "Expected '='")?;
        let ty = self.parse_type()?;
        self.eat_semi();
        Ok(Stmt {
            kind: StmtKind::TypeAlias {
                name,
                type_params,
                ty,
            },
            span,
        })
    }

    fn parse_if_stmt(&mut self) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::If, "Expected 'if'")?;
        self.expect(&TokenKind::LParen, "Expected '(' after 'if'")?;
        let cond = self.parse_expr()?;
        self.expect(&TokenKind::RParen, "Expected ')'")?;
        let then_branch = if matches!(self.peek_kind(), TokenKind::LBrace) {
            self.parse_block()?
        } else {
            vec![self.parse_stmt()?]
        };
        let else_branch = if self.eat(&TokenKind::Else) {
            if matches!(self.peek_kind(), TokenKind::LBrace) {
                Some(self.parse_block()?)
            } else {
                Some(vec![self.parse_stmt()?])
            }
        } else {
            None
        };
        Ok(Stmt {
            kind: StmtKind::If {
                cond,
                then_branch,
                else_branch,
            },
            span,
        })
    }

    fn parse_while_stmt(&mut self) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::While, "Expected 'while'")?;
        self.expect(&TokenKind::LParen, "Expected '('")?;
        let cond = self.parse_expr()?;
        self.expect(&TokenKind::RParen, "Expected ')'")?;
        let body = if matches!(self.peek_kind(), TokenKind::LBrace) {
            self.parse_block()?
        } else {
            vec![self.parse_stmt()?]
        };
        Ok(Stmt {
            kind: StmtKind::While { cond, body },
            span,
        })
    }

    fn parse_for_stmt(&mut self) -> Result<Stmt, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::For, "Expected 'for'")?;
        self.expect(&TokenKind::LParen, "Expected '('")?;

        // Check for `for (const/let x of expr)`
        if matches!(self.peek_kind(), TokenKind::Let | TokenKind::Const) {
            let saved = self.pos;
            let is_const = matches!(self.advance().kind, TokenKind::Const);
            if let TokenKind::Ident(name) = self.peek_kind().clone() {
                self.advance();
                if self.eat(&TokenKind::Of) {
                    let iterable = self.parse_expr()?;
                    self.expect(&TokenKind::RParen, "Expected ')'")?;
                    let body = if matches!(self.peek_kind(), TokenKind::LBrace) {
                        self.parse_block()?
                    } else {
                        vec![self.parse_stmt()?]
                    };
                    return Ok(Stmt {
                        kind: StmtKind::ForOf {
                            is_const,
                            name,
                            iterable,
                            body,
                        },
                        span,
                    });
                }
            }
            self.pos = saved;
        }

        let init = if self.eat(&TokenKind::Semicolon) {
            None
        } else if matches!(self.peek_kind(), TokenKind::Let | TokenKind::Const) {
            let s = self.parse_var_decl(false)?;
            self.expect(&TokenKind::Semicolon, "Expected ';' after for initializer")?;
            Some(Box::new(s))
        } else {
            let e = self.parse_expr()?;
            let s = Stmt {
                span: e.span,
                kind: StmtKind::ExprStmt(e),
            };
            self.expect(&TokenKind::Semicolon, "Expected ';' after for initializer")?;
            Some(Box::new(s))
        };

        let cond = if self.eat(&TokenKind::Semicolon) {
            None
        } else {
            let c = self.parse_expr()?;
            self.expect(&TokenKind::Semicolon, "Expected ';' after for condition")?;
            Some(c)
        };

        let step = if matches!(self.peek_kind(), TokenKind::RParen) {
            None
        } else {
            Some(self.parse_expr()?)
        };
        self.expect(&TokenKind::RParen, "Expected ')'")?;

        let body = if matches!(self.peek_kind(), TokenKind::LBrace) {
            self.parse_block()?
        } else {
            vec![self.parse_stmt()?]
        };
        Ok(Stmt {
            kind: StmtKind::For {
                init,
                cond,
                step,
                body,
            },
            span,
        })
    }

    // ---- Types ----

    fn parse_type(&mut self) -> Result<TypeExpr, TexforgeError> {
        let first = self.parse_postfix_type()?;
        if !matches!(self.peek_kind(), TokenKind::Pipe) {
            return Ok(first);
        }
        let mut variants = vec![first];
        while self.eat(&TokenKind::Pipe) {
            variants.push(self.parse_postfix_type()?);
        }
        Ok(TypeExpr::Union(variants))
    }

    fn parse_postfix_type(&mut self) -> Result<TypeExpr, TexforgeError> {
        let mut ty = self.parse_primary_type()?;
        while self.eat(&TokenKind::LBracket) {
            self.expect(&TokenKind::RBracket, "Expected ']' in array type")?;
            ty = TypeExpr::Array(Box::new(ty));
        }
        Ok(ty)
    }

    fn parse_primary_type(&mut self) -> Result<TypeExpr, TexforgeError> {
        match self.peek_kind().clone() {
            TokenKind::Ident(name) => {
                self.advance();
                if matches!(self.peek_kind(), TokenKind::Lt) {
                    let args = self.parse_type_args()?;
                    Ok(TypeExpr::Generic { name, args })
                } else {
                    Ok(TypeExpr::Named(name))
                }
            }
            TokenKind::Null => {
                self.advance();
                Ok(TypeExpr::Named("null".to_string()))
            }
            TokenKind::LBracket => {
                self.advance();
                let mut items = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RBracket | TokenKind::Eof) {
                    items.push(self.parse_type()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RBracket, "Expected ']'")?;
                Ok(TypeExpr::Tuple(items))
            }
            TokenKind::LBrace => {
                self.advance();
                let mut fields = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
                    let name = self.expect_prop_name()?;
                    let optional = self.eat(&TokenKind::Question);
                    self.expect(&TokenKind::Colon, "Expected ':' in object type")?;
                    let ty = self.parse_type()?;
                    fields.push(ObjectTypeField { name, optional, ty });
                    if !self.eat(&TokenKind::Comma) {
                        self.eat(&TokenKind::Semicolon);
                    }
                }
                self.expect(&TokenKind::RBrace, "Expected '}'")?;
                Ok(TypeExpr::Object(fields))
            }
            TokenKind::LParen => {
                // Could be `(params) => ret` or `(Type)`
                let saved = self.pos;
                if let Ok(fn_ty) = self.try_parse_fn_type() {
                    return Ok(fn_ty);
                }
                self.pos = saved;
                self.advance(); // '('
                let inner = self.parse_type()?;
                self.expect(&TokenKind::RParen, "Expected ')'")?;
                Ok(inner)
            }
            other => Err(TexforgeError::parse(
                format!("Expected type expression (found {:?})", other),
                self.peek().span,
            )),
        }
    }

    fn try_parse_fn_type(&mut self) -> Result<TypeExpr, TexforgeError> {
        self.expect(&TokenKind::LParen, "Expected '('")?;
        let mut params = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            let name = self.expect_ident("Expected parameter name")?;
            let optional = self.eat(&TokenKind::Question);
            self.expect(&TokenKind::Colon, "Expected ':'")?;
            let ty = self.parse_type()?;
            params.push(FnTypeParam { name, optional, ty });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "Expected ')'")?;
        self.expect(&TokenKind::Arrow, "Expected '=>'")?;
        let ret = self.parse_type()?;
        Ok(TypeExpr::Function {
            params,
            ret: Box::new(ret),
        })
    }

    // ---- Expressions ----

    fn parse_expr(&mut self) -> Result<Expr, TexforgeError> {
        self.parse_assign()
    }

    fn parse_assign(&mut self) -> Result<Expr, TexforgeError> {
        let expr = self.parse_ternary()?;
        let op = match self.peek_kind() {
            TokenKind::Assign => Some(AssignOp::Assign),
            TokenKind::PlusAssign => Some(AssignOp::AddAssign),
            TokenKind::MinusAssign => Some(AssignOp::SubAssign),
            TokenKind::StarAssign => Some(AssignOp::MulAssign),
            TokenKind::SlashAssign => Some(AssignOp::DivAssign),
            _ => None,
        };
        if let Some(op) = op {
            let span = self.peek().span;
            self.advance();
            let value = self.parse_assign()?;
            return Ok(Expr {
                kind: ExprKind::Assign {
                    target: Box::new(expr),
                    op,
                    value: Box::new(value),
                },
                span,
            });
        }
        Ok(expr)
    }

    fn parse_ternary(&mut self) -> Result<Expr, TexforgeError> {
        let expr = self.parse_or()?;
        if self.eat(&TokenKind::Question) {
            let span = expr.span;
            let then_expr = self.parse_expr()?;
            self.expect(&TokenKind::Colon, "Expected ':' in ternary expression")?;
            let else_expr = self.parse_ternary()?;
            return Ok(Expr {
                kind: ExprKind::Ternary {
                    cond: Box::new(expr),
                    then_expr: Box::new(then_expr),
                    else_expr: Box::new(else_expr),
                },
                span,
            });
        }
        Ok(expr)
    }

    fn parse_or(&mut self) -> Result<Expr, TexforgeError> {
        let mut expr = self.parse_and()?;
        while self.eat(&TokenKind::OrOr) {
            let span = expr.span;
            let right = self.parse_and()?;
            expr = Expr {
                kind: ExprKind::Binary {
                    op: BinaryOp::Or,
                    left: Box::new(expr),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(expr)
    }

    fn parse_and(&mut self) -> Result<Expr, TexforgeError> {
        let mut expr = self.parse_eq()?;
        while self.eat(&TokenKind::AndAnd) {
            let span = expr.span;
            let right = self.parse_eq()?;
            expr = Expr {
                kind: ExprKind::Binary {
                    op: BinaryOp::And,
                    left: Box::new(expr),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(expr)
    }

    fn parse_eq(&mut self) -> Result<Expr, TexforgeError> {
        let mut expr = self.parse_cmp()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::EqEq => BinaryOp::Eq,
                TokenKind::NotEq => BinaryOp::Ne,
                _ => break,
            };
            let span = expr.span;
            self.advance();
            let right = self.parse_cmp()?;
            expr = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(expr),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(expr)
    }

    fn parse_cmp(&mut self) -> Result<Expr, TexforgeError> {
        let mut expr = self.parse_add()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::Le => BinaryOp::Le,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::Ge => BinaryOp::Ge,
                _ => break,
            };
            let span = expr.span;
            self.advance();
            let right = self.parse_add()?;
            expr = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(expr),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(expr)
    }

    fn parse_add(&mut self) -> Result<Expr, TexforgeError> {
        let mut expr = self.parse_mul()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => break,
            };
            let span = expr.span;
            self.advance();
            let right = self.parse_mul()?;
            expr = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(expr),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(expr)
    }

    fn parse_mul(&mut self) -> Result<Expr, TexforgeError> {
        let mut expr = self.parse_unary()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Mod,
                _ => break,
            };
            let span = expr.span;
            self.advance();
            let right = self.parse_unary()?;
            expr = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(expr),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, TexforgeError> {
        let span = self.peek().span;
        match self.peek_kind() {
            TokenKind::Minus => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Neg,
                        expr: Box::new(expr),
                    },
                    span,
                })
            }
            TokenKind::Plus => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Plus,
                        expr: Box::new(expr),
                    },
                    span,
                })
            }
            TokenKind::Bang => {
                self.advance();
                let expr = self.parse_unary()?;
                Ok(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(expr),
                    },
                    span,
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, TexforgeError> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek_kind() {
                TokenKind::Dot => {
                    let span = self.peek().span;
                    self.advance();
                    let property = self.expect_prop_name()?;
                    expr = Expr {
                        kind: ExprKind::Member {
                            object: Box::new(expr),
                            property,
                        },
                        span,
                    };
                }
                TokenKind::LParen if self.peek().span.line == self.prev_span().line => {
                    let span = self.peek().span;
                    let args = self.parse_arg_list()?;
                    expr = Expr {
                        kind: ExprKind::Call {
                            callee: Box::new(expr),
                            args,
                        },
                        span,
                    };
                }
                TokenKind::LBracket if self.peek().span.line == self.prev_span().line => {
                    let span = self.peek().span;
                    self.advance();
                    let index = self.parse_expr()?;
                    self.expect(&TokenKind::RBracket, "Expected ']'")?;
                    expr = Expr {
                        kind: ExprKind::Index {
                            object: Box::new(expr),
                            index: Box::new(index),
                        },
                        span,
                    };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_arg_list(&mut self) -> Result<Vec<Expr>, TexforgeError> {
        self.expect(&TokenKind::LParen, "Expected '('")?;
        let mut args = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RParen | TokenKind::Eof) {
            args.push(self.parse_expr()?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "Expected ')'")?;
        Ok(args)
    }

    fn parse_primary(&mut self) -> Result<Expr, TexforgeError> {
        let span = self.peek().span;
        match self.peek_kind().clone() {
            TokenKind::Number(n) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Number(n),
                    span,
                })
            }
            TokenKind::String(s) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::String(s),
                    span,
                })
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Bool(true),
                    span,
                })
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Bool(false),
                    span,
                })
            }
            TokenKind::Null => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Null,
                    span,
                })
            }
            TokenKind::This => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::This,
                    span,
                })
            }
            TokenKind::Super => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Super,
                    span,
                })
            }
            TokenKind::New => {
                self.advance();
                let mut callee_span = self.peek().span;
                let mut callee = match self.peek_kind().clone() {
                    TokenKind::Ident(name) => {
                        self.advance();
                        Expr {
                            kind: ExprKind::Ident(name),
                            span: callee_span,
                        }
                    }
                    TokenKind::LParen => {
                        self.advance();
                        let inner = self.parse_expr()?;
                        self.expect(&TokenKind::RParen, "Expected ')' after new expression")?;
                        inner
                    }
                    other => {
                        return Err(TexforgeError::parse(
                            format!("Expected class expression after 'new' (found {:?})", other),
                            callee_span,
                        ));
                    }
                };
                loop {
                    if self.eat(&TokenKind::Dot) {
                        callee_span = self.peek().span;
                        let property = self.expect_prop_name()?;
                        callee = Expr {
                            kind: ExprKind::Member {
                                object: Box::new(callee),
                                property,
                            },
                            span: callee_span,
                        };
                    } else {
                        break;
                    }
                }
                let type_args = if matches!(self.peek_kind(), TokenKind::Lt) {
                    self.parse_type_args()?
                } else {
                    Vec::new()
                };
                let args = self.parse_arg_list()?;
                Ok(Expr {
                    kind: ExprKind::New {
                        callee: Box::new(callee),
                        type_args,
                        args,
                    },
                    span,
                })
            }
            TokenKind::Ident(name) => {
                self.advance();
                // Single-param arrow function: `x => ...`
                if self.eat(&TokenKind::Arrow) {
                    let body = self.parse_arrow_body()?;
                    return Ok(Expr {
                        kind: ExprKind::ArrowFn {
                            params: vec![Param {
                                name,
                                optional: false,
                                ty: None,
                                default: None,
                                span,
                            }],
                            ret_type: None,
                            body,
                        },
                        span,
                    });
                }
                Ok(Expr {
                    kind: ExprKind::Ident(name),
                    span,
                })
            }
            TokenKind::LBracket => {
                self.advance();
                let mut items = Vec::new();
                while !matches!(self.peek_kind(), TokenKind::RBracket | TokenKind::Eof) {
                    items.push(self.parse_expr()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RBracket, "Expected ']'")?;
                Ok(Expr {
                    kind: ExprKind::Array(items),
                    span,
                })
            }
            TokenKind::Match => self.parse_match_expr(),
            TokenKind::LBrace => self.parse_object_literal(),
            TokenKind::LParen => {
                // Try arrow function first: `(params)[: ret] => body`
                let saved = self.pos;
                if let Ok(arrow) = self.try_parse_arrow_fn(span) {
                    return Ok(arrow);
                }
                self.pos = saved;
                self.advance(); // '('
                let inner = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "Expected ')'")?;
                Ok(inner)
            }
            other => Err(TexforgeError::parse(
                format!("Expected expression (found {:?})", other),
                span,
            )),
        }
    }

    fn parse_match_expr(&mut self) -> Result<Expr, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::Match, "Expected 'match'")?;
        let subject = self.parse_expr()?;
        self.expect(&TokenKind::LBrace, "Expected '{' after match subject")?;
        let mut arms = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            let mut patterns = Vec::new();
            loop {
                patterns.push(self.parse_match_pattern()?);
                if !self.eat(&TokenKind::Pipe) {
                    break;
                }
            }
            self.expect(&TokenKind::Arrow, "Expected '=>' in match arm")?;
            let body = self.parse_expr()?;
            arms.push(MatchArm { patterns, body });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace, "Expected '}' after match arms")?;
        Ok(Expr {
            kind: ExprKind::Match {
                subject: Box::new(subject),
                arms,
            },
            span,
        })
    }

    fn parse_match_pattern(&mut self) -> Result<MatchPattern, TexforgeError> {
        let span = self.peek().span;
        match self.peek_kind().clone() {
            TokenKind::Number(n) => {
                self.advance();
                Ok(MatchPattern::Number(n))
            }
            TokenKind::Minus => {
                self.advance();
                match self.peek_kind().clone() {
                    TokenKind::Number(n) => {
                        self.advance();
                        Ok(MatchPattern::Number(-n))
                    }
                    other => Err(TexforgeError::parse(
                        format!(
                            "Expected number after '-' in match pattern (found {:?})",
                            other
                        ),
                        span,
                    )),
                }
            }
            TokenKind::String(s) => {
                self.advance();
                Ok(MatchPattern::String(s))
            }
            TokenKind::True => {
                self.advance();
                Ok(MatchPattern::Bool(true))
            }
            TokenKind::False => {
                self.advance();
                Ok(MatchPattern::Bool(false))
            }
            TokenKind::Null => {
                self.advance();
                Ok(MatchPattern::Null)
            }
            TokenKind::Ident(name) if name == "_" => {
                self.advance();
                Ok(MatchPattern::Wildcard)
            }
            other => Err(TexforgeError::parse(
                format!("Expected match pattern (found {:?})", other),
                span,
            )),
        }
    }

    fn try_parse_arrow_fn(&mut self, span: Span) -> Result<Expr, TexforgeError> {
        let params = self.parse_param_list()?;
        let ret_type = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
        self.expect(&TokenKind::Arrow, "Expected '=>'")?;
        let body = self.parse_arrow_body()?;
        Ok(Expr {
            kind: ExprKind::ArrowFn {
                params,
                ret_type,
                body,
            },
            span,
        })
    }

    fn parse_arrow_body(&mut self) -> Result<ArrowBody, TexforgeError> {
        if matches!(self.peek_kind(), TokenKind::LBrace) {
            Ok(ArrowBody::Block(self.parse_block()?))
        } else {
            Ok(ArrowBody::Expr(Box::new(self.parse_expr()?)))
        }
    }

    fn parse_object_literal(&mut self) -> Result<Expr, TexforgeError> {
        let span = self.peek().span;
        self.expect(&TokenKind::LBrace, "Expected '{'")?;
        let mut props = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            if self.eat(&TokenKind::DotDotDot) {
                let expr = self.parse_expr()?;
                props.push(ObjectProp::Spread(expr));
            } else {
                let key = self.expect_prop_name()?;
                if self.eat(&TokenKind::Colon) {
                    let value = self.parse_expr()?;
                    props.push(ObjectProp::KeyValue { key, value });
                } else {
                    props.push(ObjectProp::Shorthand(key));
                }
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace, "Expected '}'")?;
        Ok(Expr {
            kind: ExprKind::Object(props),
            span,
        })
    }
}
