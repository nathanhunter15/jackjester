use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::cad::import_cad_file;
use crate::csg::{csg_intersect, csg_subtract, csg_union};
use crate::image::load_hdr;
use crate::math::{Mat4, Vec3, PI, TAU};
use crate::mesh::Mesh;
use crate::scene::{parse_hex_color, Camera, Environment, Light, Material, ParamDef, Part, Projection, Scene, Texture};

#[derive(Debug, Clone)]
pub struct ScriptError {
    pub line: usize,
    pub col: usize,
    pub message: String,
    pub snippet: Option<String>,
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "error at line {}, col {}: {}", self.line, self.col, self.message)?;
        if let Some(ref s) = self.snippet {
            write!(f, "\n  | {}", s)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct Span {
    line: usize,
    col: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum TokKind {
    Ident(String),
    Num(f64),
    Str(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Eq,
    Pipe,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    DotDot,
    Semi,
    Newline,
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokKind,
    span: Span,
}

fn tokenize(src: &str) -> Result<Vec<Token>, ScriptError> {
    let mut tokens = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut line = 1usize;
    let mut col = 1usize;

    let make_err = |line: usize, col: usize, msg: String| ScriptError {
        line,
        col,
        message: msg,
        snippet: src.lines().nth(line.saturating_sub(1)).map(|s| s.to_string()),
    };

    while i < bytes.len() {
        let b = bytes[i];
        // Whitespace (except newline)
        if b == b' ' || b == b'\t' || b == b'\r' {
            i += 1;
            col += 1;
            continue;
        }
        if b == b'\n' {
            tokens.push(Token { kind: TokKind::Newline, span: Span { line, col } });
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        // Comments: # ... or // ...
        if b == b'#' || (b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
                col += 1;
            }
            continue;
        }
        let span = Span { line, col };
        // String literal
        if b == b'"' || b == b'\'' {
            let quote = b;
            i += 1;
            col += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c == quote {
                    i += 1;
                    col += 1;
                    closed = true;
                    break;
                }
                if c == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                    col += 1;
                    match bytes[i] {
                        b'n' => s.push('\n'),
                        b't' => s.push('\t'),
                        b'\\' => s.push('\\'),
                        b'"' => s.push('"'),
                        b'\'' => s.push('\''),
                        other => s.push(other as char),
                    }
                    i += 1;
                    col += 1;
                } else {
                    if c == b'\n' {
                        return Err(make_err(line, col, "unterminated string literal".into()));
                    }
                    let ch = src[i..].chars().next().unwrap_or(c as char);
                    s.push(ch);
                    i += ch.len_utf8();
                    col += 1;
                }
            }
            if !closed {
                return Err(make_err(span.line, span.col, "unterminated string literal".into()));
            }
            tokens.push(Token { kind: TokKind::Str(s), span });
            continue;
        }
        // Number
        if b.is_ascii_digit() || (b == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
                col += 1;
            }
            if i < bytes.len() && bytes[i] == b'.' && (i + 1 >= bytes.len() || bytes[i + 1] != b'.') {
                i += 1;
                col += 1;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                    col += 1;
                }
            }
            if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                i += 1;
                col += 1;
                if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                    col += 1;
                }
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                    col += 1;
                }
            }
            let txt = &src[start..i];
            let n: f64 = txt
                .parse()
                .map_err(|_| make_err(span.line, span.col, format!("invalid number '{}'", txt)))?;
            tokens.push(Token { kind: TokKind::Num(n), span });
            continue;
        }
        // Identifier
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
                col += 1;
            }
            let ident = src[start..i].to_string();
            tokens.push(Token { kind: TokKind::Ident(ident), span });
            continue;
        }
        // Two-char operators
        if b == b'.' && i + 1 < bytes.len() && bytes[i + 1] == b'.' {
            tokens.push(Token { kind: TokKind::DotDot, span });
            i += 2;
            col += 2;
            continue;
        }
        // Single-char punctuation
        let kind = match b {
            b'(' => TokKind::LParen,
            b')' => TokKind::RParen,
            b'[' => TokKind::LBracket,
            b']' => TokKind::RBracket,
            b'{' => TokKind::LBrace,
            b'}' => TokKind::RBrace,
            b',' => TokKind::Comma,
            b':' => TokKind::Colon,
            b'=' => TokKind::Eq,
            b'|' => TokKind::Pipe,
            b'+' => TokKind::Plus,
            b'-' => TokKind::Minus,
            b'*' => TokKind::Star,
            b'/' => TokKind::Slash,
            b'%' => TokKind::Percent,
            b'^' => TokKind::Caret,
            b';' => TokKind::Semi,
            other => {
                return Err(make_err(
                    line,
                    col,
                    format!("unexpected character '{}'", other as char),
                ));
            }
        };
        tokens.push(Token { kind, span });
        i += 1;
        col += 1;
    }
    tokens.push(Token {
        kind: TokKind::Eof,
        span: Span { line, col },
    });
    Ok(tokens)
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
enum Expr {
    Num(f64),
    Str(String),
    Bool(bool),
    Ident(String, Span),
    List(Vec<Expr>, Span),
    UnaryNeg(Box<Expr>, Span),
    BinOp(Box<Expr>, BinOp, Box<Expr>, Span),
    Call {
        name: String,
        args: Vec<(Option<String>, Expr)>,
        span: Span,
    },
    Pipe {
        lhs: Box<Expr>,
        name: String,
        args: Vec<(Option<String>, Expr)>,
        span: Span,
    },
}

#[derive(Debug, Clone, Copy)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
enum Stmt {
    Let { name: String, expr: Expr, span: Span },
    Param { args: Vec<(Option<String>, Expr)>, span: Span },
    Part { name: String, expr: Expr, span: Span },
    MatDef { name: String, expr: Expr, span: Span },
    SceneTitle { args: Vec<(Option<String>, Expr)>, span: Span },
    Camera { name: String, args: Vec<(Option<String>, Expr)>, span: Span },
    Light { kind: Option<String>, args: Vec<(Option<String>, Expr)>, span: Span },
    Env { kind: String, args: Vec<(Option<String>, Expr)>, span: Span },
    Render { args: Vec<(Option<String>, Expr)>, span: Span },
    Animate { args: Vec<(Option<String>, Expr)>, span: Span },
    Group { args: Vec<(Option<String>, Expr)>, body: Vec<Stmt>, span: Span },
    FnDef { name: String, params: Vec<String>, body: Vec<Stmt>, span: Span },
    For { var: String, start: Expr, end: Expr, body: Vec<Stmt>, span: Span },
    Expr(Expr),
}

struct Parser<'a> {
    src: &'a str,
    tokens: Vec<Token>,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        &self.tokens[(self.pos + offset).min(self.tokens.len() - 1)]
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek().kind, TokKind::Newline | TokKind::Semi) {
            self.pos += 1;
        }
    }

    fn err(&self, span: &Span, msg: impl Into<String>) -> ScriptError {
        ScriptError {
            line: span.line,
            col: span.col,
            message: msg.into(),
            snippet: self.src.lines().nth(span.line.saturating_sub(1)).map(|s| s.to_string()),
        }
    }

    fn expect(&mut self, expected: TokKind, label: &str) -> Result<Token, ScriptError> {
        let tok = self.peek().clone();
        if tok.kind == expected {
            self.advance();
            Ok(tok)
        } else {
            Err(self.err(&tok.span, format!("expected {}, found {:?}", label, tok.kind)))
        }
    }

    fn expect_ident(&mut self, label: &str) -> Result<(String, Span), ScriptError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokKind::Ident(s) => {
                self.advance();
                Ok((s, tok.span))
            }
            _ => Err(self.err(&tok.span, format!("expected {}, found {:?}", label, tok.kind))),
        }
    }

    fn parse_program(&mut self) -> Result<Vec<Stmt>, ScriptError> {
        let mut stmts = Vec::new();
        self.skip_newlines();
        while self.peek().kind != TokKind::Eof {
            stmts.push(self.parse_stmt()?);
            self.skip_newlines();
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ScriptError> {
        self.skip_newlines();
        let tok = self.peek().clone();
        if let TokKind::Ident(ref kw) = tok.kind {
            match kw.as_str() {
                "let" => {
                    let span = tok.span.clone();
                    self.advance();
                    let (name, _) = self.expect_ident("variable name")?;
                    self.expect(TokKind::Eq, "'='")?;
                    let expr = self.parse_expr()?;
                    return Ok(Stmt::Let { name, expr, span });
                }
                "param" => {
                    let span = tok.span.clone();
                    self.advance();
                    let args = self.parse_call_args()?;
                    return Ok(Stmt::Param { args, span });
                }
                "part" => {
                    let span = tok.span.clone();
                    self.advance();
                    let (name, _) = self.expect_ident("part name")?;
                    self.expect(TokKind::Eq, "'='")?;
                    let expr = self.parse_expr()?;
                    return Ok(Stmt::Part { name, expr, span });
                }
                "mat" | "material" => {
                    // Check if `mat name = ...`
                    if matches!(self.peek_at(1).kind, TokKind::Ident(_))
                        && self.peek_at(2).kind == TokKind::Eq
                    {
                        let span = tok.span.clone();
                        self.advance();
                        let (name, _) = self.expect_ident("material name")?;
                        self.expect(TokKind::Eq, "'='")?;
                        let expr = self.parse_expr()?;
                        return Ok(Stmt::MatDef { name, expr, span });
                    }
                }
                "scene" => {
                    if self.peek_at(1).kind == TokKind::LParen {
                        let span = tok.span.clone();
                        self.advance();
                        let args = self.parse_call_args()?;
                        return Ok(Stmt::SceneTitle { args, span });
                    }
                }
                "group" => {
                    let span = tok.span.clone();
                    self.advance();
                    let args = self.parse_call_args()?;
                    self.skip_newlines();
                    self.expect(TokKind::LBrace, "'{'")?;
                    let mut body = Vec::new();
                    self.skip_newlines();
                    while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
                        body.push(self.parse_stmt()?);
                        self.skip_newlines();
                    }
                    self.expect(TokKind::RBrace, "'}'")?;
                    return Ok(Stmt::Group { args, body, span });
                }
                "fn" | "def" => {
                    let span = tok.span.clone();
                    self.advance();
                    let (name, _) = self.expect_ident("function name")?;
                    self.expect(TokKind::LParen, "'('")?;
                    let mut params = Vec::new();
                    self.skip_newlines();
                    while self.peek().kind != TokKind::RParen && self.peek().kind != TokKind::Eof {
                        let (p, _) = self.expect_ident("parameter name")?;
                        params.push(p);
                        self.skip_newlines();
                        if self.peek().kind == TokKind::Comma {
                            self.advance();
                            self.skip_newlines();
                        } else {
                            break;
                        }
                    }
                    self.expect(TokKind::RParen, "')'")?;
                    self.skip_newlines();
                    self.expect(TokKind::LBrace, "'{'")?;
                    let mut body = Vec::new();
                    self.skip_newlines();
                    while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
                        body.push(self.parse_stmt()?);
                        self.skip_newlines();
                    }
                    self.expect(TokKind::RBrace, "'}'")?;
                    return Ok(Stmt::FnDef { name, params, body, span });
                }
                "camera" => {
                    let span = tok.span.clone();
                    self.advance();
                    let name = if let TokKind::Ident(n) = self.peek().kind.clone() {
                        self.advance();
                        n
                    } else {
                        "main".to_string()
                    };
                    let args = self.parse_call_args()?;
                    return Ok(Stmt::Camera { name, args, span });
                }
                "light" => {
                    let span = tok.span.clone();
                    self.advance();
                    let kind = if let TokKind::Ident(k) = self.peek().kind.clone() {
                        self.advance();
                        Some(k)
                    } else {
                        None
                    };
                    let args = self.parse_call_args()?;
                    return Ok(Stmt::Light { kind, args, span });
                }
                "env" | "environment" => {
                    let span = tok.span.clone();
                    self.advance();
                    let (kind, _) = self.expect_ident("environment type (studio, sky, gradient, solid, hdri)")?;
                    let args = if self.peek().kind == TokKind::LParen {
                        self.parse_call_args()?
                    } else {
                        Vec::new()
                    };
                    return Ok(Stmt::Env { kind, args, span });
                }
                "render" | "settings" => {
                    let span = tok.span.clone();
                    self.advance();
                    let args = self.parse_call_args()?;
                    return Ok(Stmt::Render { args, span });
                }
                "animate" | "anim" => {
                    let span = tok.span.clone();
                    self.advance();
                    let args = self.parse_call_args()?;
                    return Ok(Stmt::Animate { args, span });
                }
                "for" => {
                    let span = tok.span.clone();
                    self.advance();
                    let (var, _) = self.expect_ident("loop variable")?;
                    let (in_kw, in_span) = self.expect_ident("'in'")?;
                    if in_kw != "in" {
                        return Err(self.err(&in_span, "expected 'in' in for loop"));
                    }
                    let start = self.parse_add()?;
                    self.expect(TokKind::DotDot, "'..'")?;
                    let end = self.parse_add()?;
                    self.skip_newlines();
                    self.expect(TokKind::LBrace, "'{'")?;
                    let mut body = Vec::new();
                    self.skip_newlines();
                    while self.peek().kind != TokKind::RBrace && self.peek().kind != TokKind::Eof {
                        body.push(self.parse_stmt()?);
                        self.skip_newlines();
                    }
                    self.expect(TokKind::RBrace, "'}'")?;
                    return Ok(Stmt::For { var, start, end, body, span });
                }
                _ => {}
            }
        }
        let expr = self.parse_expr()?;
        Ok(Stmt::Expr(expr))
    }

    fn parse_call_args(&mut self) -> Result<Vec<(Option<String>, Expr)>, ScriptError> {
        self.expect(TokKind::LParen, "'('")?;
        let mut args = Vec::new();
        self.skip_newlines();
        if self.peek().kind == TokKind::RParen {
            self.advance();
            return Ok(args);
        }
        loop {
            self.skip_newlines();
            // Check for named argument `ident = expr` or `ident: expr`
            let key = if let TokKind::Ident(name) = self.peek().kind.clone() {
                if matches!(self.peek_at(1).kind, TokKind::Eq | TokKind::Colon) {
                    self.advance();
                    self.advance();
                    Some(name)
                } else {
                    None
                }
            } else {
                None
            };
            let expr = self.parse_expr()?;
            args.push((key, expr));
            self.skip_newlines();
            match self.peek().kind {
                TokKind::Comma => {
                    self.advance();
                    self.skip_newlines();
                    if self.peek().kind == TokKind::RParen {
                        self.advance();
                        break;
                    }
                }
                TokKind::RParen => {
                    self.advance();
                    break;
                }
                _ => {
                    let t = self.peek().clone();
                    return Err(self.err(&t.span, "expected ',' or ')' in argument list"));
                }
            }
        }
        Ok(args)
    }

    fn parse_expr(&mut self) -> Result<Expr, ScriptError> {
        self.parse_pipe()
    }

    fn parse_pipe(&mut self) -> Result<Expr, ScriptError> {
        let mut lhs = self.parse_add()?;
        loop {
            // Allow multiline pipes: newline followed by `|`
            let save = self.pos;
            while self.peek().kind == TokKind::Newline {
                self.pos += 1;
            }
            if self.peek().kind == TokKind::Pipe {
                self.advance();
                while self.peek().kind == TokKind::Newline {
                    self.pos += 1;
                }
                let (name, span) = self.expect_ident("pipe stage name")?;
                let args = if self.peek().kind == TokKind::LParen {
                    self.parse_call_args()?
                } else {
                    Vec::new()
                };
                lhs = Expr::Pipe {
                    lhs: Box::new(lhs),
                    name,
                    args,
                    span,
                };
            } else {
                self.pos = save;
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, ScriptError> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek().kind {
                TokKind::Plus => BinOp::Add,
                TokKind::Minus => BinOp::Sub,
                _ => break,
            };
            let span = self.advance().span;
            let rhs = self.parse_mul()?;
            lhs = Expr::BinOp(Box::new(lhs), op, Box::new(rhs), span);
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, ScriptError> {
        let mut lhs = self.parse_pow()?;
        loop {
            let op = match self.peek().kind {
                TokKind::Star => BinOp::Mul,
                TokKind::Slash => BinOp::Div,
                TokKind::Percent => BinOp::Rem,
                _ => break,
            };
            let span = self.advance().span;
            let rhs = self.parse_pow()?;
            lhs = Expr::BinOp(Box::new(lhs), op, Box::new(rhs), span);
        }
        Ok(lhs)
    }

    fn parse_pow(&mut self) -> Result<Expr, ScriptError> {
        let lhs = self.parse_unary()?;
        if self.peek().kind == TokKind::Caret {
            let span = self.advance().span;
            let rhs = self.parse_pow()?;
            return Ok(Expr::BinOp(Box::new(lhs), BinOp::Pow, Box::new(rhs), span));
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, ScriptError> {
        if self.peek().kind == TokKind::Minus {
            let span = self.advance().span;
            let e = self.parse_unary()?;
            return Ok(Expr::UnaryNeg(Box::new(e), span));
        }
        if self.peek().kind == TokKind::Plus {
            self.advance();
            return self.parse_unary();
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr, ScriptError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokKind::Num(n) => {
                self.advance();
                Ok(Expr::Num(n))
            }
            TokKind::Str(s) => {
                self.advance();
                Ok(Expr::Str(s))
            }
            TokKind::Ident(name) => {
                self.advance();
                if name == "true" {
                    return Ok(Expr::Bool(true));
                }
                if name == "false" {
                    return Ok(Expr::Bool(false));
                }
                if self.peek().kind == TokKind::LParen {
                    let args = self.parse_call_args()?;
                    Ok(Expr::Call { name, args, span: tok.span })
                } else {
                    Ok(Expr::Ident(name, tok.span))
                }
            }
            TokKind::LParen => {
                let span = self.advance().span;
                self.skip_newlines();
                if self.peek().kind == TokKind::RParen {
                    self.advance();
                    return Ok(Expr::List(Vec::new(), span));
                }
                let first = self.parse_expr()?;
                self.skip_newlines();
                if self.peek().kind == TokKind::Comma {
                    let mut items = vec![first];
                    while self.peek().kind == TokKind::Comma {
                        self.advance();
                        self.skip_newlines();
                        if self.peek().kind == TokKind::RParen {
                            break;
                        }
                        items.push(self.parse_expr()?);
                        self.skip_newlines();
                    }
                    self.expect(TokKind::RParen, "')'")?;
                    Ok(Expr::List(items, span))
                } else {
                    self.expect(TokKind::RParen, "')'")?;
                    Ok(first)
                }
            }
            TokKind::LBracket => {
                let span = self.advance().span;
                let mut items = Vec::new();
                self.skip_newlines();
                if self.peek().kind == TokKind::RBracket {
                    self.advance();
                    return Ok(Expr::List(items, span));
                }
                loop {
                    self.skip_newlines();
                    items.push(self.parse_expr()?);
                    self.skip_newlines();
                    match self.peek().kind {
                        TokKind::Comma => {
                            self.advance();
                            self.skip_newlines();
                            if self.peek().kind == TokKind::RBracket {
                                self.advance();
                                break;
                            }
                        }
                        TokKind::RBracket => {
                            self.advance();
                            break;
                        }
                        _ => {
                            let t = self.peek().clone();
                            return Err(self.err(&t.span, "expected ',' or ']' in list"));
                        }
                    }
                }
                Ok(Expr::List(items, span))
            }
            _ => Err(self.err(&tok.span, format!("unexpected token {:?}", tok.kind))),
        }
    }
}

#[derive(Debug, Clone)]
enum Val {
    Num(f64),
    Bool(bool),
    Str(String),
    List(Vec<Val>),
    Mesh(Mesh, Option<Material>, f64, Option<String>), // mesh, material, smooth_angle, optional declared name
    Mat(Material),
}

impl Val {
    fn as_num(&self, span: &Span, src: &str) -> Result<f64, ScriptError> {
        match self {
            Val::Num(n) => Ok(*n),
            _ => Err(make_err(src, span, format!("expected number, got {}", self.type_name()))),
        }
    }

    fn as_bool(&self, span: &Span, src: &str) -> Result<bool, ScriptError> {
        match self {
            Val::Bool(b) => Ok(*b),
            Val::Num(n) => Ok(*n != 0.0),
            _ => Err(make_err(src, span, format!("expected bool, got {}", self.type_name()))),
        }
    }

    fn as_str(&self, span: &Span, src: &str) -> Result<&str, ScriptError> {
        match self {
            Val::Str(s) => Ok(s.as_str()),
            _ => Err(make_err(src, span, format!("expected string, got {}", self.type_name()))),
        }
    }

    fn as_vec3(&self, span: &Span, src: &str) -> Result<Vec3, ScriptError> {
        match self {
            Val::List(items) if items.len() == 3 => Ok(Vec3::new(
                items[0].as_num(span, src)?,
                items[1].as_num(span, src)?,
                items[2].as_num(span, src)?,
            )),
            Val::Num(n) => Ok(Vec3::splat(*n)),
            Val::Str(s) if s.starts_with('#') => {
                parse_hex_color(s).map_err(|e| make_err(src, span, e))
            }
            _ => Err(make_err(src, span, "expected [x, y, z] vector or #hex color".into())),
        }
    }

    fn as_color(&self, span: &Span, src: &str) -> Result<Vec3, ScriptError> {
        match self {
            Val::Str(s) => parse_hex_color(s).map_err(|e| make_err(src, span, e)),
            _ => self.as_vec3(span, src),
        }
    }

    fn as_mesh(&self, span: &Span, src: &str) -> Result<(Mesh, Option<Material>, f64), ScriptError> {
        match self {
            Val::Mesh(m, mat, sa, _) => Ok((m.clone(), mat.clone(), *sa)),
            _ => Err(make_err(src, span, format!("expected 3D shape, got {}", self.type_name()))),
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            Val::Num(_) => "number",
            Val::Bool(_) => "bool",
            Val::Str(_) => "string",
            Val::List(_) => "list",
            Val::Mesh(_, _, _, _) => "shape",
            Val::Mat(_) => "material",
        }
    }
}

fn make_err(src: &str, span: &Span, message: String) -> ScriptError {
    ScriptError {
        line: span.line,
        col: span.col,
        message,
        snippet: src.lines().nth(span.line.saturating_sub(1)).map(|s| s.to_string()),
    }
}

struct EvalArgs {
    pos: Vec<Val>,
    named: HashMap<String, Val>,
}

impl EvalArgs {
    fn get_num(&self, name: &str, idx: usize, default: Option<f64>, span: &Span, src: &str) -> Result<f64, ScriptError> {
        if let Some(v) = self.named.get(name) {
            return v.as_num(span, src);
        }
        if let Some(v) = self.pos.get(idx) {
            return v.as_num(span, src);
        }
        default.ok_or_else(|| make_err(src, span, format!("missing required argument '{}'", name)))
    }

    fn get_opt_num(&self, name: &str, idx: Option<usize>, span: &Span, src: &str) -> Result<Option<f64>, ScriptError> {
        if let Some(v) = self.named.get(name) {
            return Ok(Some(v.as_num(span, src)?));
        }
        if let Some(i) = idx {
            if let Some(v) = self.pos.get(i) {
                return Ok(Some(v.as_num(span, src)?));
            }
        }
        Ok(None)
    }

    fn get_val(&self, name: &str, idx: usize) -> Option<&Val> {
        self.named.get(name).or_else(|| self.pos.get(idx))
    }
}

#[derive(Debug, Clone)]
struct UserFn {
    params: Vec<String>,
    body: Vec<Stmt>,
}

struct Evaluator<'a> {
    src: &'a str,
    base_dir: Option<&'a Path>,
    vars: HashMap<String, Val>,
    overrides: HashMap<String, f64>,
    materials: HashMap<String, Material>,
    funcs: HashMap<String, UserFn>,
    group_stack: Vec<(String, Mat4)>,
    scene: Scene,
    auto_part_idx: usize,
    t_val: f64,
}

impl<'a> Evaluator<'a> {
    fn new(
        src: &'a str,
        base_dir: Option<&'a Path>,
        t: f64,
        frame: usize,
        time: f64,
        overrides: HashMap<String, f64>,
    ) -> Self {
        let mut vars = HashMap::new();
        vars.insert("pi".into(), Val::Num(PI));
        vars.insert("tau".into(), Val::Num(TAU));
        vars.insert("t".into(), Val::Num(t));
        vars.insert("frame".into(), Val::Num(frame as f64));
        vars.insert("time".into(), Val::Num(time));
        Self {
            src,
            base_dir,
            vars,
            overrides,
            materials: HashMap::new(),
            funcs: HashMap::new(),
            group_stack: Vec::new(),
            scene: Scene::default(),
            auto_part_idx: 0,
            t_val: t,
        }
    }

    fn current_group_name(&self) -> Option<String> {
        if self.group_stack.is_empty() {
            None
        } else {
            Some(
                self.group_stack
                    .iter()
                    .map(|(n, _)| n.as_str())
                    .collect::<Vec<_>>()
                    .join("/"),
            )
        }
    }

    fn current_group_mat(&self) -> Option<Mat4> {
        if self.group_stack.is_empty() {
            return None;
        }
        let mut m = Mat4::IDENTITY;
        for (_, gm) in &self.group_stack {
            m = m.mul_mat(*gm);
        }
        Some(m)
    }

    fn push_part(&mut self, base_name: &str, mut mesh: Mesh, mat: Option<Material>, smooth_angle: f64) {
        if let Some(gm) = self.current_group_mat() {
            mesh.transform(gm);
        }
        let mut part_name = base_name.to_string();
        if self.scene.parts.iter().any(|p| p.name == part_name) {
            let mut idx = 1;
            while self.scene.parts.iter().any(|p| p.name == format!("{}_{}", base_name, idx)) {
                idx += 1;
            }
            part_name = format!("{}_{}", base_name, idx);
        }
        self.scene.parts.push(Part {
            name: part_name,
            group: self.current_group_name(),
            mesh,
            material: mat.unwrap_or_default(),
            smooth_angle,
        });
    }

    fn eval_args(&mut self, args: &[(Option<String>, Expr)]) -> Result<EvalArgs, ScriptError> {
        let mut pos = Vec::new();
        let mut named = HashMap::new();
        for (k, e) in args {
            let v = self.eval_expr(e)?;
            if let Some(name) = k {
                named.insert(name.clone(), v);
            } else {
                pos.push(v);
            }
        }
        Ok(EvalArgs { pos, named })
    }

    fn eval_stmts(&mut self, stmts: &[Stmt]) -> Result<(), ScriptError> {
        for s in stmts {
            self.eval_stmt(s)?;
        }
        Ok(())
    }

    fn eval_stmt(&mut self, stmt: &Stmt) -> Result<(), ScriptError> {
        match stmt {
            Stmt::Let { name, expr, .. } => {
                let v = self.eval_expr(expr)?;
                self.vars.insert(name.clone(), v);
            }
            Stmt::Param { args, span } => {
                let a = self.eval_args(args)?;
                let name = a
                    .get_val("name", 0)
                    .ok_or_else(|| make_err(self.src, span, "param requires a name string".into()))?
                    .as_str(span, self.src)?
                    .to_string();
                let default_val = a.get_num("default", 1, Some(0.0), span, self.src)?;
                let min_v = a.get_num("min", 2, Some(default_val - 1.0), span, self.src)?;
                let max_v = a.get_num("max", 3, Some(default_val + 1.0), span, self.src)?;
                let step = a.get_num("step", 4, Some(((max_v - min_v) / 100.0).max(0.001)), span, self.src)?;
                let unit = a
                    .named
                    .get("unit")
                    .map(|v| v.as_str(span, self.src))
                    .transpose()?
                    .unwrap_or("")
                    .to_string();
                let resolved = self.overrides.get(&name).copied().unwrap_or(default_val);
                self.vars.insert(name.clone(), Val::Num(resolved));
                self.scene.params.push(ParamDef {
                    name,
                    value: resolved,
                    min: min_v,
                    max: max_v,
                    step,
                    unit,
                });
            }
            Stmt::MatDef { name, expr, span } => {
                let v = self.eval_expr(expr)?;
                match v {
                    Val::Mat(mut m) => {
                        m.name = name.clone();
                        self.materials.insert(name.clone(), m.clone());
                        self.vars.insert(name.clone(), Val::Mat(m));
                    }
                    _ => return Err(make_err(self.src, span, "expected material expression".into())),
                }
            }
            Stmt::SceneTitle { args, span } => {
                let a = self.eval_args(args)?;
                if let Some(v) = a.get_val("title", 0).or_else(|| a.named.get("name")) {
                    self.scene.title = v.as_str(span, self.src)?.to_string();
                }
            }
            Stmt::Group { args, body, span } => {
                let a = self.eval_args(args)?;
                let gname = a
                    .get_val("name", 0)
                    .map(|v| v.as_str(span, self.src))
                    .transpose()?
                    .unwrap_or("group")
                    .to_string();
                let mut m = Mat4::IDENTITY;
                if let Some(v) = a.named.get("scale") {
                    let s = v.as_vec3(span, self.src)?;
                    m = Mat4::scale(s.x, s.y, s.z).mul_mat(m);
                }
                if let Some(v) = a.named.get("rot").or_else(|| a.named.get("rotation")) {
                    let r = v.as_vec3(span, self.src)?;
                    m = Mat4::rot_xyz(r.x, r.y, r.z).mul_mat(m);
                }
                if let Some(v) = a.named.get("move").or_else(|| a.named.get("position")).or_else(|| a.named.get("pos")) {
                    let p = v.as_vec3(span, self.src)?;
                    m = Mat4::translate(p.x, p.y, p.z).mul_mat(m);
                }
                self.group_stack.push((gname, m));
                let res = self.eval_stmts(body);
                self.group_stack.pop();
                res?;
            }
            Stmt::FnDef { name, params, body, .. } => {
                self.funcs.insert(
                    name.clone(),
                    UserFn {
                        params: params.clone(),
                        body: body.clone(),
                    },
                );
            }
            Stmt::Part { name, expr, span } => {
                let v = self.eval_expr(expr)?;
                let (mesh, mat, smooth_angle) = v.as_mesh(span, self.src)?;
                self.push_part(name, mesh, mat, smooth_angle);
            }
            Stmt::Camera { name, args, span } => {
                let a = self.eval_args(args)?;
                let mut cam = Camera::default();
                cam.name = name.clone();
                if let Some(v) = a
                    .named
                    .get("position")
                    .or_else(|| a.get_val("pos", 0))
                {
                    cam.pos = v.as_vec3(span, self.src)?;
                }
                if let Some(v) = a
                    .named
                    .get("target")
                    .or_else(|| a.named.get("look_at"))
                    .or_else(|| a.pos.get(1))
                {
                    cam.target = v.as_vec3(span, self.src)?;
                }
                if let Some(v) = a.named.get("up") {
                    cam.up = v.as_vec3(span, self.src)?;
                }
                if let Some(fl) = a.get_opt_num("focal_length", None, span, self.src)? {
                    cam.set_focal_length_mm(fl);
                }
                if let Some(fov) = a.get_opt_num("fov", Some(2), span, self.src)? {
                    cam.fov = fov.clamp(5.0, 150.0);
                }
                if let Some(proj) = a.named.get("projection").or_else(|| a.named.get("mode")) {
                    let ps = proj.as_str(span, self.src)?.to_lowercase();
                    cam.projection = if ps.starts_with("ortho") {
                        Projection::Orthographic
                    } else {
                        Projection::Perspective
                    };
                }
                if let Some(os) = a.get_opt_num("ortho_scale", None, span, self.src)?.or(a.get_opt_num("ortho", None, span, self.src)?) {
                    cam.ortho_scale = os.max(0.01);
                    if a.named.contains_key("ortho") && !a.named.contains_key("projection") {
                        cam.projection = Projection::Orthographic;
                    }
                }
                if let Some(Val::List(cr)) = a.named.get("crop") {
                    if cr.len() == 4 {
                        let x0 = cr[0].as_num(span, self.src)?.clamp(0.0, 0.99);
                        let y0 = cr[1].as_num(span, self.src)?.clamp(0.0, 0.99);
                        let x1 = cr[2].as_num(span, self.src)?.clamp(x0 + 0.01, 1.0);
                        let y1 = cr[3].as_num(span, self.src)?.clamp(y0 + 0.01, 1.0);
                        cam.crop = [x0, y0, x1, y1];
                    }
                }
                if let Some(fstop) = a.get_opt_num("fstop", None, span, self.src)? {
                    let fl_m = a.get_opt_num("focal_length", None, span, self.src)?.unwrap_or(50.0) * 0.001;
                    cam.aperture = (fl_m / (2.0 * fstop.max(0.7))).clamp(0.0, 0.25);
                }
                if let Some(ap) = a.get_opt_num("aperture", Some(3), span, self.src)? {
                    cam.aperture = ap.max(0.0);
                }
                if let Some(f) = a.get_opt_num("focus", Some(4), span, self.src)? {
                    cam.focus = Some(f.max(0.001));
                }
                self.scene.cameras.push(cam);
            }
            Stmt::Light { kind, args, span } => {
                let a = self.eval_args(args)?;
                let color = if let Some(v) = a.named.get("color") {
                    v.as_color(span, self.src)?
                } else {
                    Vec3::ONE
                };
                // Support both `light area(pos=...)` and Pythonic `light("key", type="area", power=1200)`
                let (light_name, resolved_kind, pos_offset) = if let Some(k) = kind {
                    (format!("light_{}", self.scene.lights.len() + 1), k.clone(), 0usize)
                } else {
                    let lname = a
                        .pos
                        .first()
                        .and_then(|v| match v {
                            Val::Str(s) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| format!("light_{}", self.scene.lights.len() + 1));
                    let k = a
                        .named
                        .get("type")
                        .or_else(|| a.named.get("kind"))
                        .map(|v| v.as_str(span, self.src))
                        .transpose()?
                        .unwrap_or("area")
                        .to_string();
                    (lname, k, 1usize)
                };
                match resolved_kind.as_str() {
                    "point" | "sphere" => {
                        let pos = a
                            .named
                            .get("position")
                            .or_else(|| a.named.get("pos"))
                            .or_else(|| a.pos.get(pos_offset))
                            .map(|v| v.as_vec3(span, self.src))
                            .transpose()?
                            .unwrap_or(Vec3::new(2.0, -2.0, 3.0));
                        let power = a.get_num("power", pos_offset + 1, Some(50.0), span, self.src)?.max(0.0);
                        let radius = a.get_num("radius", pos_offset + 2, Some(0.05), span, self.src)?.max(0.0);
                        self.scene.lights.push(Light::Point {
                            name: light_name,
                            pos,
                            color,
                            power,
                            radius,
                        });
                    }
                    "area" | "rect" | "softbox" => {
                        let pos = a
                            .named
                            .get("position")
                            .or_else(|| a.named.get("pos"))
                            .or_else(|| a.pos.get(pos_offset))
                            .map(|v| v.as_vec3(span, self.src))
                            .transpose()?
                            .unwrap_or(Vec3::new(3.0, -3.5, 4.5));
                        let target = if let Some(v) = a.named.get("target").or_else(|| a.pos.get(pos_offset + 1)) {
                            v.as_vec3(span, self.src)?
                        } else {
                            Vec3::ZERO
                        };
                        let (w, h) = if let Some(sz) = a.named.get("size") {
                            match sz {
                                Val::List(l) if l.len() == 2 => {
                                    (l[0].as_num(span, self.src)?, l[1].as_num(span, self.src)?)
                                }
                                Val::Num(s) => (*s, *s),
                                _ => return Err(make_err(self.src, span, "area light size must be [w, h] or number".into())),
                            }
                        } else {
                            let w = a.get_num("width", pos_offset + 2, Some(0.8), span, self.src)?;
                            let h = a.get_num("height", pos_offset + 3, Some(0.8), span, self.src)?;
                            (w, h)
                        };
                        let power = a.get_num("power", pos_offset + 4, Some(40.0), span, self.src)?.max(0.0);
                        let normal = (target - pos).normalize();
                        let up_hint = if normal.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z };
                        let right = normal.cross(up_hint).normalize();
                        let up = right.cross(normal).normalize();
                        self.scene.lights.push(Light::Area {
                            name: light_name,
                            pos,
                            u: right * w.abs().max(1e-4),
                            v: up * h.abs().max(1e-4),
                            normal,
                            area: (w.abs() * h.abs()).max(1e-6),
                            color,
                            power,
                        });
                    }
                    "spot" | "spotlight" => {
                        let pos = a
                            .named
                            .get("position")
                            .or_else(|| a.named.get("pos"))
                            .or_else(|| a.pos.get(pos_offset))
                            .map(|v| v.as_vec3(span, self.src))
                            .transpose()?
                            .unwrap_or(Vec3::new(1.0, -1.0, 2.0));
                        let target = if let Some(v) = a.named.get("target").or_else(|| a.pos.get(pos_offset + 1)) {
                            v.as_vec3(span, self.src)?
                        } else {
                            Vec3::ZERO
                        };
                        let dir = (target - pos).normalize();
                        let power = a.get_num("power", pos_offset + 2, Some(80.0), span, self.src)?.max(0.0);
                        let angle = a.get_num("angle", pos_offset + 3, Some(35.0), span, self.src)?.clamp(2.0, 160.0);
                        let blend = a.get_num("blend", pos_offset + 4, Some(0.25), span, self.src)?.clamp(0.01, 0.95);
                        let radius = a.get_num("radius", pos_offset + 5, Some(0.04), span, self.src)?.max(0.0);
                        let outer = (angle * 0.5).to_radians().cos();
                        let inner = (angle * 0.5 * (1.0 - blend)).to_radians().cos();
                        self.scene.lights.push(Light::Spot {
                            name: light_name,
                            pos,
                            dir,
                            color,
                            power,
                            radius,
                            cos_inner: inner,
                            cos_outer: outer,
                        });
                    }
                    "sun" | "directional" => {
                        let dir = if let Some(v) = a.named.get("dir").or_else(|| a.named.get("direction")).or_else(|| a.pos.get(pos_offset)) {
                            v.as_vec3(span, self.src)?.normalize()
                        } else {
                            Vec3::new(0.5, -0.4, 0.75).normalize()
                        };
                        let power = a.get_num("power", pos_offset + 1, Some(4.0), span, self.src)?.max(0.0);
                        let angle = a.get_num("angle", pos_offset + 2, Some(1.5), span, self.src)?.clamp(0.05, 30.0);
                        self.scene.lights.push(Light::Sun {
                            name: light_name,
                            dir,
                            color,
                            power,
                            cos_angle: (angle * 0.5).to_radians().cos(),
                        });
                    }
                    _ => {
                        return Err(make_err(
                            self.src,
                            span,
                            format!("unknown light type '{}' (expected point, area, spot, or sun)", resolved_kind),
                        ));
                    }
                }
            }
            Stmt::Env { kind, args, span } => {
                let a = self.eval_args(args)?;
                match kind.as_str() {
                    "studio" => {
                        let intensity = a.get_num("intensity", 0, Some(1.0), span, self.src)?.max(0.0);
                        let warmth = a.get_num("warmth", 1, Some(0.15), span, self.src)?;
                        self.scene.env = Environment::Studio { intensity, warmth };
                    }
                    "sky" => {
                        let sun_dir = if let Some(v) = a.named.get("sun_dir").or_else(|| a.named.get("sun")) {
                            v.as_vec3(span, self.src)?.normalize()
                        } else {
                            Vec3::new(0.5, -0.4, 0.65).normalize()
                        };
                        let turbidity = a.get_num("turbidity", 0, Some(2.5), span, self.src)?;
                        let exposure = a.get_num("exposure", 1, Some(1.0), span, self.src)?;
                        self.scene.env = Environment::Sky {
                            sun_dir,
                            turbidity,
                            exposure,
                        };
                    }
                    "gradient" => {
                        let zenith = if let Some(v) = a.named.get("zenith").or_else(|| a.pos.get(0)) {
                            v.as_color(span, self.src)?
                        } else {
                            Vec3::new(0.15, 0.25, 0.55)
                        };
                        let horizon = if let Some(v) = a.named.get("horizon").or_else(|| a.pos.get(1)) {
                            v.as_color(span, self.src)?
                        } else {
                            Vec3::new(0.75, 0.80, 0.88)
                        };
                        let ground = if let Some(v) = a.named.get("ground").or_else(|| a.pos.get(2)) {
                            v.as_color(span, self.src)?
                        } else {
                            Vec3::new(0.12, 0.11, 0.10)
                        };
                        let intensity = a.get_num("intensity", 3, Some(1.0), span, self.src)?;
                        self.scene.env = Environment::Gradient {
                            zenith,
                            horizon,
                            ground,
                            intensity,
                        };
                    }
                    "solid" | "color" => {
                        let c = if let Some(v) = a.get_val("color", 0) {
                            v.as_color(span, self.src)?
                        } else {
                            Vec3::ZERO
                        };
                        self.scene.env = Environment::Solid(c);
                    }
                    "hdri" => {
                        let path_str = a
                            .get_val("path", 0)
                            .ok_or_else(|| make_err(self.src, span, "env hdri requires a file path".into()))?
                            .as_str(span, self.src)?;
                        let resolved = if Path::new(path_str).is_absolute() {
                            std::path::PathBuf::from(path_str)
                        } else if let Some(dir) = self.base_dir {
                            dir.join(path_str)
                        } else {
                            std::path::PathBuf::from(path_str)
                        };
                        let img = load_hdr(&resolved).map_err(|e| make_err(self.src, span, e))?;
                        let intensity = a.get_num("intensity", 1, Some(1.0), span, self.src)?;
                        let rotation = a.get_num("rotation", 2, Some(0.0), span, self.src)?;
                        self.scene.env = Environment::Hdri {
                            image: Arc::new(img),
                            intensity,
                            rotation,
                        };
                    }
                    _ => {
                        return Err(make_err(
                            self.src,
                            span,
                            format!("unknown environment '{}' (expected studio, sky, gradient, solid, hdri)", kind),
                        ));
                    }
                }
            }
            Stmt::Render { args, span } => {
                let a = self.eval_args(args)?;
                if let Some(Val::List(res)) = a.named.get("resolution") {
                    if res.len() == 2 {
                        self.scene.settings.width = (res[0].as_num(span, self.src)? as usize).clamp(16, 4096);
                        self.scene.settings.height = (res[1].as_num(span, self.src)? as usize).clamp(16, 4096);
                    }
                }
                if let Some(w) = a.get_opt_num("width", Some(0), span, self.src)? {
                    self.scene.settings.width = (w as usize).clamp(16, 4096);
                }
                if let Some(h) = a.get_opt_num("height", Some(1), span, self.src)? {
                    self.scene.settings.height = (h as usize).clamp(16, 4096);
                }
                if let Some(s) = a.get_opt_num("spp", Some(2), span, self.src)? {
                    self.scene.settings.spp = (s as usize).clamp(1, 4096);
                }
                if let Some(b) = a.get_opt_num("bounces", None, span, self.src)? {
                    self.scene.settings.max_bounces = (b as usize).clamp(1, 32);
                }
                if let Some(e) = a.get_opt_num("exposure", None, span, self.src)? {
                    self.scene.settings.exposure = e.max(0.01);
                }
                if let Some(d) = a.named.get("denoise") {
                    self.scene.settings.denoise = d.as_bool(span, self.src)?;
                }
                if let Some(tr) = a.named.get("transparent") {
                    self.scene.settings.transparent = tr.as_bool(span, self.src)?;
                }
                if let Some(pm) = a.named.get("premultiplied") {
                    self.scene.settings.premultiplied = pm.as_bool(span, self.src)?;
                }
                if let Some(am) = a.named.get("alpha_mode") {
                    let s = am.as_str(span, self.src)?;
                    self.scene.settings.premultiplied = s.eq_ignore_ascii_case("premultiplied");
                }
            }
            Stmt::Animate { args, span } => {
                let a = self.eval_args(args)?;
                if let Some(f) = a.get_opt_num("frames", Some(0), span, self.src)? {
                    self.scene.settings.frames = (f as usize).clamp(1, 600);
                }
                if let Some(fps) = a.get_opt_num("fps", Some(1), span, self.src)? {
                    self.scene.settings.fps = (fps as usize).clamp(1, 60);
                }
            }
            Stmt::For {
                var,
                start,
                end,
                body,
                span,
            } => {
                let s = self.eval_expr(start)?.as_num(span, self.src)?.round() as i64;
                let e = self.eval_expr(end)?.as_num(span, self.src)?.round() as i64;
                if e - s > 2000 {
                    return Err(make_err(self.src, span, "for loop exceeds 2000 iterations".into()));
                }
                let prev = self.vars.get(var).cloned();
                for i in s..e {
                    self.vars.insert(var.clone(), Val::Num(i as f64));
                    self.eval_stmts(body)?;
                }
                if let Some(p) = prev {
                    self.vars.insert(var.clone(), p);
                } else {
                    self.vars.remove(var);
                }
            }
            Stmt::Expr(expr) => {
                let v = self.eval_expr(expr)?;
                match v {
                    Val::Mesh(mesh, mat, smooth_angle, declared_name) => {
                        let name = declared_name.unwrap_or_else(|| {
                            self.auto_part_idx += 1;
                            format!("part_{}", self.auto_part_idx)
                        });
                        self.push_part(&name, mesh, mat, smooth_angle);
                    }
                    Val::Mat(m) => {
                        // Pythonic `material("chrome", metallic=1.0, roughness=0.15)` statement!
                        if m.name != "default" {
                            self.materials.insert(m.name.clone(), m.clone());
                            self.vars.insert(m.name.clone(), Val::Mat(m));
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<Val, ScriptError> {
        match expr {
            Expr::Num(n) => Ok(Val::Num(*n)),
            Expr::Str(s) => Ok(Val::Str(s.clone())),
            Expr::Bool(b) => Ok(Val::Bool(*b)),
            Expr::Ident(name, span) => {
                if let Some(v) = self.vars.get(name) {
                    return Ok(v.clone());
                }
                if let Some(m) = self.materials.get(name) {
                    return Ok(Val::Mat(m.clone()));
                }
                if let Some(m) = Material::preset(name) {
                    return Ok(Val::Mat(m));
                }
                Err(make_err(
                    self.src,
                    span,
                    format!("undefined identifier '{}'", name),
                ))
            }
            Expr::List(items, _) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    out.push(self.eval_expr(it)?);
                }
                Ok(Val::List(out))
            }
            Expr::UnaryNeg(e, span) => {
                let n = self.eval_expr(e)?.as_num(span, self.src)?;
                Ok(Val::Num(-n))
            }
            Expr::BinOp(l, op, r, span) => {
                let lv = self.eval_expr(l)?;
                let rv = self.eval_expr(r)?;
                // Support shorthand CSG with `+` (union) and `-` (subtract) on shapes!
                if let (Val::Mesh(lm, lmat, lsa, lname), Val::Mesh(rm, _, _, _)) = (&lv, &rv) {
                    return match op {
                        BinOp::Add => Ok(Val::Mesh(csg_union(lm, rm), lmat.clone(), *lsa, lname.clone())),
                        BinOp::Sub => Ok(Val::Mesh(csg_subtract(lm, rm), lmat.clone(), *lsa, lname.clone())),
                        _ => Err(make_err(self.src, span, "only '+' (union) and '-' (subtract) work on shapes".into())),
                    };
                }
                let a = lv.as_num(span, self.src)?;
                let b = rv.as_num(span, self.src)?;
                let res = match op {
                    BinOp::Add => a + b,
                    BinOp::Sub => a - b,
                    BinOp::Mul => a * b,
                    BinOp::Div => {
                        if b.abs() < 1e-15 {
                            return Err(make_err(self.src, span, "division by zero".into()));
                        }
                        a / b
                    }
                    BinOp::Rem => a % b,
                    BinOp::Pow => a.powf(b),
                };
                Ok(Val::Num(res))
            }
            Expr::Call { name, args, span } => self.eval_call(name, args, span),
            Expr::Pipe { lhs, name, args, span } => {
                let base = self.eval_expr(lhs)?;
                self.eval_pipe(base, name, args, span)
            }
        }
    }

    fn eval_call(
        &mut self,
        name: &str,
        args: &[(Option<String>, Expr)],
        span: &Span,
    ) -> Result<Val, ScriptError> {
        let a = self.eval_args(args)?;
        match name {
            // Math functions
            "sin" => Ok(Val::Num(a.get_num("x", 0, None, span, self.src)?.sin())),
            "cos" => Ok(Val::Num(a.get_num("x", 0, None, span, self.src)?.cos())),
            "tan" => Ok(Val::Num(a.get_num("x", 0, None, span, self.src)?.tan())),
            "sqrt" => Ok(Val::Num(a.get_num("x", 0, None, span, self.src)?.max(0.0).sqrt())),
            "abs" => Ok(Val::Num(a.get_num("x", 0, None, span, self.src)?.abs())),
            "floor" => Ok(Val::Num(a.get_num("x", 0, None, span, self.src)?.floor())),
            "ceil" => Ok(Val::Num(a.get_num("x", 0, None, span, self.src)?.ceil())),
            "deg" => Ok(Val::Num(a.get_num("x", 0, None, span, self.src)?.to_radians())),
            "rad" => Ok(Val::Num(a.get_num("x", 0, None, span, self.src)?.to_degrees())),
            "min" => Ok(Val::Num(
                a.get_num("a", 0, None, span, self.src)?
                    .min(a.get_num("b", 1, None, span, self.src)?),
            )),
            "max" => Ok(Val::Num(
                a.get_num("a", 0, None, span, self.src)?
                    .max(a.get_num("b", 1, None, span, self.src)?),
            )),
            "clamp" => {
                let x = a.get_num("x", 0, None, span, self.src)?;
                let lo = a.get_num("lo", 1, None, span, self.src)?;
                let hi = a.get_num("hi", 2, None, span, self.src)?;
                Ok(Val::Num(x.clamp(lo, hi)))
            }
            "lerp" => {
                let x = a.get_num("a", 0, None, span, self.src)?;
                let y = a.get_num("b", 1, None, span, self.src)?;
                let f = a.get_num("t", 2, None, span, self.src)?;
                Ok(Val::Num(x + (y - x) * f))
            }
            "pow" => {
                let x = a.get_num("a", 0, None, span, self.src)?;
                let y = a.get_num("b", 1, None, span, self.src)?;
                Ok(Val::Num(x.powf(y)))
            }
            "ease_in" => {
                let x = a.get_num("t", 0, Some(self.t_val), span, self.src)?.clamp(0.0, 1.0);
                Ok(Val::Num(x * x * x))
            }
            "ease_out" => {
                let x = a.get_num("t", 0, Some(self.t_val), span, self.src)?.clamp(0.0, 1.0);
                let inv = 1.0 - x;
                Ok(Val::Num(1.0 - inv * inv * inv))
            }
            "ease_in_out" => {
                let x = a.get_num("t", 0, Some(self.t_val), span, self.src)?.clamp(0.0, 1.0);
                let v = if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 };
                Ok(Val::Num(v))
            }
            "smoothstep" => {
                let e0 = a.get_num("e0", 0, Some(0.0), span, self.src)?;
                let e1 = a.get_num("e1", 1, Some(1.0), span, self.src)?;
                let x = a.get_num("x", 2, Some(self.t_val), span, self.src)?;
                let u = ((x - e0) / (e1 - e0).max(1e-9)).clamp(0.0, 1.0);
                Ok(Val::Num(u * u * (3.0 - 2.0 * u)))
            }
            "bounce" => {
                let x = a.get_num("t", 0, Some(self.t_val), span, self.src)?.clamp(0.0, 1.0);
                Ok(Val::Num((x * PI).sin().abs()))
            }
            "osc" => {
                let freq = a.get_num("freq", 0, Some(1.0), span, self.src)?;
                let amp = a.get_num("amp", 1, Some(1.0), span, self.src)?;
                let phase = a.get_num("phase", 2, Some(0.0), span, self.src)?;
                let offset = a.get_num("offset", 3, Some(0.0), span, self.src)?;
                Ok(Val::Num(offset + amp * ((freq * self.t_val + phase) * TAU).sin()))
            }
            "pingpong" => {
                let freq = a.get_num("freq", 0, Some(1.0), span, self.src)?;
                let lo = a.get_num("lo", 1, Some(0.0), span, self.src)?;
                let hi = a.get_num("hi", 2, Some(1.0), span, self.src)?;
                let u = ((self.t_val * freq) % 1.0 + 1.0) % 1.0;
                let tri = if u < 0.5 { u * 2.0 } else { (1.0 - u) * 2.0 };
                let ease = a.named.get("ease").map(|v| v.as_str(span, self.src)).transpose()?.unwrap_or("ease_in_out");
                let e = match ease {
                    "linear" => tri,
                    "ease_in" => tri * tri * tri,
                    "ease_out" => 1.0 - (1.0 - tri).powi(3),
                    _ => tri * tri * (3.0 - 2.0 * tri),
                };
                Ok(Val::Num(lo + (hi - lo) * e))
            }
            "pulse" => {
                let freq = a.get_num("freq", 0, Some(1.0), span, self.src)?;
                let width = a.get_num("width", 1, Some(0.35), span, self.src)?.clamp(0.05, 0.99);
                let phase = a.get_num("phase", 2, Some(0.0), span, self.src)?;
                let w = ((freq * self.t_val + phase) * TAU).sin() * 0.5 + 0.5;
                let p = ((w - (1.0 - width)) / width).clamp(0.0, 1.0);
                Ok(Val::Num(p * p * (3.0 - 2.0 * p)))
            }
            "keyframe" => {
                let keys_val = a
                    .get_val("keys", 0)
                    .ok_or_else(|| make_err(self.src, span, "keyframe requires keys=[[t0, v0], ...]".into()))?;
                let mut keys = parse_points_2d(keys_val, span, self.src)?;
                if keys.is_empty() {
                    return Ok(Val::Num(0.0));
                }
                keys.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(std::cmp::Ordering::Equal));
                let cur_t = a.get_num("t", 1, Some(self.t_val), span, self.src)?;
                let ease = a
                    .named
                    .get("ease")
                    .map(|v| v.as_str(span, self.src))
                    .transpose()?
                    .unwrap_or("ease_in_out");
                if cur_t <= keys[0].0 {
                    return Ok(Val::Num(keys[0].1));
                }
                if cur_t >= keys.last().unwrap().0 {
                    return Ok(Val::Num(keys.last().unwrap().1));
                }
                for w in keys.windows(2) {
                    if cur_t >= w[0].0 && cur_t <= w[1].0 {
                        let u = ((cur_t - w[0].0) / (w[1].0 - w[0].0).max(1e-9)).clamp(0.0, 1.0);
                        let e = match ease {
                            "linear" => u,
                            "ease_in" => u * u * u,
                            "ease_out" => 1.0 - (1.0 - u).powi(3),
                            _ => u * u * (3.0 - 2.0 * u),
                        };
                        return Ok(Val::Num(w[0].1 + (w[1].1 - w[0].1) * e));
                    }
                }
                Ok(Val::Num(keys[0].1))
            }

            // CAD file import (.step, .stp, .stl, .obj, .ply, .3mf, .dxf)
            "import_cad" | "cad" => {
                let path_str = a
                    .get_val("path", 0)
                    .ok_or_else(|| make_err(self.src, span, "import_cad requires a file path".into()))?
                    .as_str(span, self.src)?;
                let units = a
                    .named
                    .get("units")
                    .map(|v| v.as_str(span, self.src))
                    .transpose()?;
                let units_opt = units.filter(|u| !u.eq_ignore_ascii_case("auto"));
                let resolved = if Path::new(path_str).is_absolute() {
                    std::path::PathBuf::from(path_str)
                } else if let Some(dir) = self.base_dir {
                    let p = dir.join(path_str);
                    if p.exists() { p } else { std::path::PathBuf::from(path_str) }
                } else {
                    std::path::PathBuf::from(path_str)
                };
                let res = import_cad_file(&resolved, units_opt)
                    .map_err(|e| make_err(self.src, span, e))?;
                self.scene.cad_features.extend(res.features);
                let mut merged = Mesh::empty();
                let mut first_mat = None;
                let mut first_name = None;
                for p in res.parts {
                    if first_mat.is_none() {
                        first_mat = Some(p.material.clone());
                        first_name = Some(p.name.clone());
                    }
                    merged.append(&p.mesh);
                }
                self.finalize_primitive(merged, 38.0, first_name, first_mat, &a, span)
            }

            // 3D Primitives (supports BOTH concise `sphere(0.15)` and Pythonic `sphere("core", radius=1.0, material="chrome")`)
            "box" => {
                let (dname, off) = extract_opt_name(&a);
                let w = a.get_num("w", off, None, span, self.src).or_else(|_| a.get_num("width", off, Some(0.2), span, self.src))?;
                let d = a.get_num("d", off + 1, None, span, self.src).or_else(|_| a.get_num("depth", off + 1, Some(w), span, self.src))?;
                let h = a.get_num("h", off + 2, None, span, self.src).or_else(|_| a.get_num("height", off + 2, Some(w), span, self.src))?;
                let bevel = a.get_num("bevel", off + 3, Some(0.0), span, self.src)?;
                let segs = a.get_num("segs", off + 4, Some(3.0), span, self.src)? as usize;
                let m = if bevel > 1e-6 {
                    Mesh::make_bevel_box(w, d, h, bevel, segs)
                } else {
                    Mesh::make_box(w, d, h)
                };
                self.finalize_primitive(m, 40.0, dname, None, &a, span)
            }
            "cube" => {
                let (dname, off) = extract_opt_name(&a);
                let s = a.get_num("size", off, Some(0.2), span, self.src)?;
                let bevel = a.get_num("bevel", off + 1, Some(0.0), span, self.src)?;
                let segs = a.get_num("segs", off + 2, Some(3.0), span, self.src)? as usize;
                let m = if bevel > 1e-6 {
                    Mesh::make_bevel_box(s, s, s, bevel, segs)
                } else {
                    Mesh::make_box(s, s, s)
                };
                self.finalize_primitive(m, 40.0, dname, None, &a, span)
            }
            "sphere" => {
                let (dname, off) = extract_opt_name(&a);
                let r = a
                    .get_num("r", off, None, span, self.src)
                    .or_else(|_| a.get_num("radius", off, Some(0.15), span, self.src))?;
                let segs = a.get_num("segs", off + 1, Some(36.0), span, self.src)? as usize;
                self.finalize_primitive(Mesh::make_sphere(r, segs), 60.0, dname, None, &a, span)
            }
            "cylinder" | "cyl" => {
                let (dname, off) = extract_opt_name(&a);
                let r = a
                    .get_num("r", off, None, span, self.src)
                    .or_else(|_| a.get_num("radius", off, None, span, self.src))
                    .or_else(|_| a.get_num("r1", off, Some(0.1), span, self.src))?;
                let (r1, r2, h, segs) = if a.named.contains_key("r2") {
                    let r2 = a.get_num("r2", off + 1, Some(r), span, self.src)?;
                    let h = a.get_num("h", off + 2, None, span, self.src).or_else(|_| a.get_num("height", off + 2, Some(0.25), span, self.src))?;
                    let segs = a.get_num("segs", off + 3, Some(36.0), span, self.src)? as usize;
                    (r, r2, h, segs)
                } else {
                    let h = a.get_num("h", off + 1, None, span, self.src).or_else(|_| a.get_num("height", off + 1, Some(0.25), span, self.src))?;
                    let segs = a.get_num("segs", off + 2, Some(36.0), span, self.src)? as usize;
                    (r, r, h, segs)
                };
                self.finalize_primitive(Mesh::make_cylinder(r1, r2, h, segs), 45.0, dname, None, &a, span)
            }
            "cone" => {
                let (dname, off) = extract_opt_name(&a);
                let r = a.get_num("r", off, None, span, self.src).or_else(|_| a.get_num("radius", off, Some(0.12), span, self.src))?;
                let h = a.get_num("h", off + 1, None, span, self.src).or_else(|_| a.get_num("height", off + 1, Some(0.25), span, self.src))?;
                let segs = a.get_num("segs", off + 2, Some(36.0), span, self.src)? as usize;
                self.finalize_primitive(Mesh::make_cone(r, h, segs), 45.0, dname, None, &a, span)
            }
            "prism" => {
                let (dname, off) = extract_opt_name(&a);
                let sides = (a.get_num("sides", off, Some(6.0), span, self.src)? as usize).max(3);
                let r = a.get_num("r", off + 1, None, span, self.src).or_else(|_| a.get_num("radius", off + 1, Some(0.1), span, self.src))?;
                let h = a.get_num("h", off + 2, None, span, self.src).or_else(|_| a.get_num("height", off + 2, Some(0.2), span, self.src))?;
                self.finalize_primitive(Mesh::make_cylinder(r, r, h, sides), 20.0, dname, None, &a, span)
            }
            "torus" => {
                let (dname, off) = extract_opt_name(&a);
                let major = a
                    .get_num("major", off, None, span, self.src)
                    .or_else(|_| a.get_num("radius", off, Some(0.15), span, self.src))?;
                let minor = a
                    .get_num("minor", off + 1, None, span, self.src)
                    .or_else(|_| a.get_num("tube", off + 1, Some(0.045), span, self.src))?;
                let segs = a.get_num("segs", off + 2, Some(40.0), span, self.src)? as usize;
                let tube = a.get_num("tube_segs", off + 3, Some(24.0), span, self.src)? as usize;
                self.finalize_primitive(Mesh::make_torus(major, minor, segs, tube), 65.0, dname, None, &a, span)
            }
            "torus_knot" => {
                let (dname, off) = extract_opt_name(&a);
                let p = a.get_num("p", off, Some(3.0), span, self.src)? as i32;
                let q = a.get_num("q", off + 1, Some(5.0), span, self.src)? as i32;
                let major = a.get_num("major", off + 2, Some(0.24), span, self.src)?;
                let minor = a.get_num("minor", off + 3, Some(0.095), span, self.src)?;
                let tube = a.get_num("tube", off + 4, Some(0.032), span, self.src)?;
                let segs = a.get_num("segs", off + 5, Some(120.0), span, self.src)? as usize;
                let tube_segs = a.get_num("tube_segs", off + 6, Some(16.0), span, self.src)? as usize;
                self.finalize_primitive(crate::parametric_geo::make_torus_knot(p, q, major, minor, tube, segs, tube_segs), 65.0, dname, None, &a, span)
            }
            "flower_of_life" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let rings = a.get_num("rings", off + 1, Some(2.0), span, self.src)? as usize;
                let tube = a.get_num("tube", off + 2, Some(0.014), span, self.src)?;
                let segs = a.get_num("segs", off + 3, Some(28.0), span, self.src)? as usize;
                self.finalize_primitive(crate::parametric_geo::make_flower_of_life_3d(radius, rings, tube, segs), 60.0, dname, None, &a, span)
            }
            "metatrons_cube" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let node_r = a.get_num("node_r", off + 1, Some(0.024), span, self.src)?;
                let strut_r = a.get_num("strut_r", off + 2, Some(0.007), span, self.src)?;
                self.finalize_primitive(crate::parametric_geo::make_metatrons_cube_3d(radius, node_r, strut_r), 45.0, dname, None, &a, span)
            }
            "vesica_piscis" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.24), span, self.src)?;
                let tube = a.get_num("tube", off + 1, Some(0.018), span, self.src)?;
                let rings = a.get_num("rings", off + 2, Some(3.0), span, self.src)? as usize;
                self.finalize_primitive(crate::parametric_geo::make_vesica_piscis_3d(radius, tube, rings), 60.0, dname, None, &a, span)
            }
            "sri_yantra" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let layers = a.get_num("layers", off + 1, Some(4.0), span, self.src)? as usize;
                let height = a.get_num("height", off + 2, Some(0.14), span, self.src)?;
                self.finalize_primitive(crate::parametric_geo::make_sri_yantra_3d(radius, layers, height), 30.0, dname, None, &a, span)
            }
            "fibonacci_spiral" => {
                let (dname, off) = extract_opt_name(&a);
                let count = a.get_num("count", off, Some(64.0), span, self.src)? as usize;
                let radius = a.get_num("radius", off + 1, Some(0.34), span, self.src)?;
                let pod_r = a.get_num("pod_r", off + 2, Some(0.022), span, self.src)?;
                let height = a.get_num("height", off + 3, Some(0.16), span, self.src)?;
                self.finalize_primitive(crate::parametric_geo::make_fibonacci_spiral_3d(count, radius, pod_r, height), 60.0, dname, None, &a, span)
            }
            "icosahedron" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.26), span, self.src)?;
                let subdiv = a.get_num("subdiv", off + 1, Some(0.0), span, self.src)? as usize;
                let cage_r = a.get_num("cage_r", off + 2, Some(0.0), span, self.src)?;
                self.finalize_primitive(crate::parametric_geo::make_icosahedron_3d(radius, subdiv, cage_r), 25.0, dname, None, &a, span)
            }
            "dodecahedron" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.28), span, self.src)?;
                let strut_r = a.get_num("strut_r", off + 1, Some(0.011), span, self.src)?;
                self.finalize_primitive(crate::parametric_geo::make_dodecahedron_3d(radius, strut_r), 45.0, dname, None, &a, span)
            }
            "biomorphic_cell" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.25), span, self.src)?;
                let lobes = a.get_num("lobes", off + 1, Some(5.0), span, self.src)? as usize;
                let freq = a.get_num("freq", off + 2, Some(4.0), span, self.src)?;
                let amp = a.get_num("amp", off + 3, Some(0.30), span, self.src)?;
                let segs = a.get_num("segs", off + 4, Some(40.0), span, self.src)? as usize;
                self.finalize_primitive(crate::parametric_geo::make_biomorphic_cell_3d(radius, lobes, freq, amp, segs), 65.0, dname, None, &a, span)
            }
            "neural_network" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let nodes = a.get_num("nodes", off + 1, Some(18.0), span, self.src)? as usize;
                let tube_r = a.get_num("tube_r", off + 2, Some(0.008), span, self.src)?;
                let seed = a.get_num("seed", off + 3, Some(108.0), span, self.src)? as u64;
                self.finalize_primitive(crate::parametric_geo::make_neural_network_3d(radius, nodes, tube_r, seed), 50.0, dname, None, &a, span)
            }
            "coral_branch" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let depth = a.get_num("depth", off + 1, Some(3.0), span, self.src)? as usize;
                let spread = a.get_num("spread", off + 2, Some(34.0), span, self.src)?;
                let seed = a.get_num("seed", off + 3, Some(77.0), span, self.src)? as u64;
                self.finalize_primitive(crate::parametric_geo::make_coral_branch_3d(radius, depth, spread, seed), 50.0, dname, None, &a, span)
            }
            "recursive_fractal" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let depth = a.get_num("depth", off + 1, Some(2.0), span, self.src)? as usize;
                self.finalize_primitive(crate::parametric_geo::make_recursive_fractal_3d(radius, depth), 25.0, dname, None, &a, span)
            }
            "mandala_bloom" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let petals = a.get_num("petals", off + 1, Some(12.0), span, self.src)? as usize;
                let layers = a.get_num("layers", off + 2, Some(3.0), span, self.src)? as usize;
                let wave = a.get_num("wave", off + 3, Some(0.35), span, self.src)?;
                self.finalize_primitive(crate::parametric_geo::make_mandala_bloom_3d(radius, petals, layers, wave), 60.0, dname, None, &a, span)
            }
            "concentric_rings" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let rings = a.get_num("rings", off + 1, Some(4.0), span, self.src)? as usize;
                let depth = a.get_num("depth", off + 2, Some(0.08), span, self.src)?;
                let bevel = a.get_num("bevel", off + 3, Some(0.012), span, self.src)?;
                let carve_depth = a.get_num("carve_depth", off + 4, Some(0.14), span, self.src)?;
                let segs = a.get_num("segs", off + 5, Some(44.0), span, self.src)? as usize;
                self.finalize_primitive(crate::geo_architect::make_concentric_rings(radius, rings, depth, bevel, carve_depth, segs), 45.0, dname, None, &a, span)
            }
            "circular_grid" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let count = a.get_num("count", off + 1, Some(6.0), span, self.src)? as usize;
                let depth = a.get_num("depth", off + 2, Some(0.06), span, self.src)?;
                let tube_w = a.get_num("tube_w", off + 3, Some(0.016), span, self.src)?;
                let segs = a.get_num("segs", off + 4, Some(32.0), span, self.src)? as usize;
                self.finalize_primitive(crate::geo_architect::make_circular_grid(radius, count, depth, tube_w, segs), 45.0, dname, None, &a, span)
            }
            "twisted_torus" => {
                let (dname, off) = extract_opt_name(&a);
                let major = a.get_num("major", off, Some(0.24), span, self.src)?;
                let minor = a.get_num("minor", off + 1, Some(0.08), span, self.src)?;
                let twists = a.get_num("twists", off + 2, Some(3.0), span, self.src)? as i32;
                let ribs = a.get_num("ribs", off + 3, Some(8.0), span, self.src)? as i32;
                let rib_depth = a.get_num("rib_depth", off + 4, Some(0.22), span, self.src)?;
                let segs = a.get_num("segs", off + 5, Some(96.0), span, self.src)? as usize;
                let tube_segs = a.get_num("tube_segs", off + 6, Some(24.0), span, self.src)? as usize;
                self.finalize_primitive(crate::geo_architect::make_twisted_torus(major, minor, twists, ribs, rib_depth, segs, tube_segs), 65.0, dname, None, &a, span)
            }
            "polyhedral_shell" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.30), span, self.src)?;
                let subdiv = a.get_num("subdiv", off + 1, Some(0.0), span, self.src)? as usize;
                let depth = a.get_num("depth", off + 2, Some(0.032), span, self.src)?;
                let aperture = a.get_num("aperture", off + 3, Some(0.42), span, self.src)?;
                self.finalize_primitive(crate::geo_architect::make_polyhedral_shell(radius, subdiv, depth, aperture), 40.0, dname, None, &a, span)
            }
            "radial_lattice" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let spokes = a.get_num("spokes", off + 1, Some(12.0), span, self.src)? as usize;
                let rings = a.get_num("rings", off + 2, Some(3.0), span, self.src)? as usize;
                let depth = a.get_num("depth", off + 3, Some(0.06), span, self.src)?;
                let bevel = a.get_num("bevel", off + 4, Some(0.01), span, self.src)?;
                self.finalize_primitive(crate::geo_architect::make_radial_lattice(radius, spokes, rings, depth, bevel), 42.0, dname, None, &a, span)
            }
            "golden_spiral_wheel" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let count = a.get_num("count", off + 1, Some(8.0), span, self.src)? as usize;
                let depth = a.get_num("depth", off + 2, Some(0.07), span, self.src)?;
                let bevel = a.get_num("bevel", off + 3, Some(0.01), span, self.src)?;
                self.finalize_primitive(crate::geo_architect::make_golden_spiral_wheel(radius, count, depth, bevel), 48.0, dname, None, &a, span)
            }
            "parametric_rose" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.30), span, self.src)?;
                let petals = a.get_num("petals", off + 1, Some(12.0), span, self.src)? as usize;
                let depth = a.get_num("depth", off + 2, Some(0.09), span, self.src)?;
                let mut ecfg = crate::mesh::ExtrudeSculptConfig::default();
                ecfg.depth = depth;
                if let Some(v) = a.named.get("profile") { ecfg.profile = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("layers") { ecfg.layers = (v.as_num(span, self.src)? as usize).clamp(1, 6); }
                if let Some(v) = a.named.get("inset") { ecfg.inset = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel") { ecfg.bevel = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel_style") { ecfg.bevel_style = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("hollow") { ecfg.hollow = v.as_bool(span, self.src)?; }
                if let Some(v) = a.named.get("wall") { ecfg.wall_thickness = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("carve") { ecfg.carve_pattern = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("carve_depth") { ecfg.carve_depth = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("subdiv") { ecfg.subdivisions = (v.as_num(span, self.src)? as usize).clamp(1, 6); }
                let segs = a.get_num("segs", off + 3, Some(64.0), span, self.src)? as usize;
                self.finalize_primitive(crate::geo_architect::make_parametric_rose(radius, petals, &ecfg, segs), 45.0, dname, None, &a, span)
            }
            "mandala_medallion" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let petals = a.get_num("petals", off + 1, Some(12.0), span, self.src)? as usize;
                let layers = a.get_num("layers", off + 2, Some(3.0), span, self.src)? as usize;
                let mut ecfg = crate::mesh::ExtrudeSculptConfig::default();
                if let Some(v) = a.named.get("depth") { ecfg.depth = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("profile") { ecfg.profile = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("inset") { ecfg.inset = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel") { ecfg.bevel = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel_style") { ecfg.bevel_style = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("hollow") { ecfg.hollow = v.as_bool(span, self.src)?; }
                if let Some(v) = a.named.get("wall") { ecfg.wall_thickness = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("carve") { ecfg.carve_pattern = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("carve_depth") { ecfg.carve_depth = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("subdiv") { ecfg.subdivisions = (v.as_num(span, self.src)? as usize).clamp(1, 6); }
                self.finalize_primitive(crate::geo_architect::make_mandala_medallion(radius, petals, layers, &ecfg), 46.0, dname, None, &a, span)
            }
            "vesica_arch" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let layers = a.get_num("layers", off + 1, Some(3.0), span, self.src)? as usize;
                let mut ecfg = crate::mesh::ExtrudeSculptConfig::default();
                if let Some(v) = a.named.get("depth") { ecfg.depth = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("profile") { ecfg.profile = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("bevel") { ecfg.bevel = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel_style") { ecfg.bevel_style = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("wall") { ecfg.wall_thickness = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("carve") { ecfg.carve_pattern = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("carve_depth") { ecfg.carve_depth = v.as_num(span, self.src)?; }
                self.finalize_primitive(crate::geo_architect::make_vesica_arch(radius, layers, &ecfg), 44.0, dname, None, &a, span)
            }
            "modular_orrery" => {
                let (dname, off) = extract_opt_name(&a);
                let radius = a.get_num("radius", off, Some(0.32), span, self.src)?;
                let satellites = a.get_num("satellites", off + 1, Some(6.0), span, self.src)? as usize;
                let mut ecfg = crate::mesh::ExtrudeSculptConfig::default();
                if let Some(v) = a.named.get("depth") { ecfg.depth = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("profile") { ecfg.profile = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("layers") { ecfg.layers = (v.as_num(span, self.src)? as usize).clamp(1, 6); }
                if let Some(v) = a.named.get("bevel") { ecfg.bevel = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel_style") { ecfg.bevel_style = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("wall") { ecfg.wall_thickness = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("carve") { ecfg.carve_pattern = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("carve_depth") { ecfg.carve_depth = v.as_num(span, self.src)?; }
                let parts: Vec<Mesh> = crate::geo_architect::make_modular_orrery(radius, satellites, &ecfg).into_iter().map(|(_, m)| m).collect();
                self.finalize_primitive(Mesh::merge_all(&parts), 45.0, dname, None, &a, span)
            }
            "sculpt_extrude" => {
                let pts_val = a
                    .get_val("points", 0)
                    .ok_or_else(|| make_err(self.src, span, "sculpt_extrude requires points=[[x, y], ...]".into()))?;
                let pts = parse_points_2d(pts_val, span, self.src)?;
                let mut ecfg = crate::mesh::ExtrudeSculptConfig::default();
                ecfg.depth = a.get_num("depth", 1, None, span, self.src).or_else(|_| a.get_num("h", 1, Some(0.09), span, self.src))?;
                if let Some(v) = a.named.get("profile") { ecfg.profile = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("layers") { ecfg.layers = (v.as_num(span, self.src)? as usize).clamp(1, 6); }
                if let Some(v) = a.named.get("inset") { ecfg.inset = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel") { ecfg.bevel = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel_segs") { ecfg.bevel_segs = (v.as_num(span, self.src)? as usize).clamp(1, 8); }
                if let Some(v) = a.named.get("bevel_style") { ecfg.bevel_style = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("hollow") { ecfg.hollow = v.as_bool(span, self.src)?; }
                if let Some(v) = a.named.get("wall") { ecfg.wall_thickness = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("carve") { ecfg.carve_pattern = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("carve_depth") { ecfg.carve_depth = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("subdiv") { ecfg.subdivisions = (v.as_num(span, self.src)? as usize).clamp(1, 6); }
                self.finalize_primitive(Mesh::make_sculpted_extrude(&pts, &ecfg), 42.0, None, None, &a, span)
            }
            "extrude_holes" => {
                let outer_val = a
                    .get_val("outer", 0)
                    .or_else(|| a.get_val("points", 0))
                    .ok_or_else(|| make_err(self.src, span, "extrude_holes requires outer=[[x, y], ...]".into()))?;
                let outer = parse_points_2d(outer_val, span, self.src)?;
                let mut holes: Vec<Vec<(f64, f64)>> = Vec::new();
                if let Some(Val::List(hlist)) = a.get_val("holes", 1) {
                    for hv in hlist {
                        if let Ok(hp) = parse_points_2d(hv, span, self.src) {
                            if hp.len() >= 3 {
                                holes.push(hp);
                            }
                        }
                    }
                }
                let mut ecfg = crate::mesh::ExtrudeSculptConfig::default();
                ecfg.depth = a.get_num("depth", 2, None, span, self.src).or_else(|_| a.get_num("h", 2, Some(0.085), span, self.src))?;
                if let Some(v) = a.named.get("profile") { ecfg.profile = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("layers") { ecfg.layers = (v.as_num(span, self.src)? as usize).clamp(1, 6); }
                if let Some(v) = a.named.get("inset") { ecfg.inset = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel") { ecfg.bevel = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("bevel_segs") { ecfg.bevel_segs = (v.as_num(span, self.src)? as usize).clamp(1, 5); }
                if let Some(v) = a.named.get("bevel_style") { ecfg.bevel_style = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("hollow") { ecfg.hollow = v.as_bool(span, self.src)?; }
                if let Some(v) = a.named.get("wall") { ecfg.wall_thickness = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("carve") { ecfg.carve_pattern = v.as_str(span, self.src)?.to_lowercase(); }
                if let Some(v) = a.named.get("carve_depth") { ecfg.carve_depth = v.as_num(span, self.src)?; }
                if let Some(v) = a.named.get("subdiv") { ecfg.subdivisions = (v.as_num(span, self.src)? as usize).clamp(1, 4); }
                self.finalize_primitive(Mesh::make_extrude_with_holes(&outer, &holes, &ecfg), 38.0, None, None, &a, span)
            }
            "image_relief" => {
                let raw_path = a
                    .get_val("path", 0)
                    .ok_or_else(|| make_err(self.src, span, "image_relief requires path=\"...\"".into()))?
                    .as_str(span, self.src)?;
                let p = {
                    let direct = std::path::PathBuf::from(&raw_path);
                    if direct.exists() {
                        direct
                    } else if let Some(base) = self.base_dir {
                        let cand = base.join(&raw_path);
                        if cand.exists() { cand } else { base.join("..").join(&raw_path) }
                    } else {
                        direct
                    }
                };
                let width = a.get_num("width", 1, Some(0.60), span, self.src)?;
                let depth = a.get_num("depth", 2, Some(0.06), span, self.src)?;
                let res = a.get_num("res", 3, Some(84.0), span, self.src)? as usize;
                let invert = a.named.get("invert").map(|v| v.as_bool(span, self.src)).transpose()?.unwrap_or(false);
                let mesh = crate::img2d::make_image_relief_mesh(&p, width, depth, res, invert)
                    .map_err(|e| make_err(self.src, span, format!("image_relief failed: {}", e)))?;
                self.finalize_primitive(mesh, 48.0, None, None, &a, span)
            }
            "capsule" => {
                let (dname, off) = extract_opt_name(&a);
                let r = a.get_num("r", off, None, span, self.src).or_else(|_| a.get_num("radius", off, Some(0.08), span, self.src))?;
                let h = a.get_num("h", off + 1, None, span, self.src).or_else(|_| a.get_num("height", off + 1, Some(0.32), span, self.src))?;
                let segs = a.get_num("segs", off + 2, Some(32.0), span, self.src)? as usize;
                self.finalize_primitive(Mesh::make_capsule(r, h, segs), 60.0, dname, None, &a, span)
            }
            "plane" => {
                let (dname, off) = extract_opt_name(&a);
                let w = a.get_num("w", off, None, span, self.src).or_else(|_| a.get_num("size", off, Some(6.0), span, self.src))?;
                let d = a.get_num("d", off + 1, Some(w), span, self.src)?;
                self.finalize_primitive(Mesh::make_plane(w, d), 30.0, dname, None, &a, span)
            }
            "disc" | "disk" => {
                let (dname, off) = extract_opt_name(&a);
                let r = a.get_num("r", off, None, span, self.src).or_else(|_| a.get_num("radius", off, Some(2.0), span, self.src))?;
                let segs = a.get_num("segs", off + 1, Some(48.0), span, self.src)? as usize;
                self.finalize_primitive(Mesh::make_disc(r, segs), 30.0, dname, None, &a, span)
            }
            "lathe" => {
                let pts_val = a
                    .get_val("points", 0)
                    .ok_or_else(|| make_err(self.src, span, "lathe requires points=[[r, z], ...]".into()))?;
                let pts = parse_points_2d(pts_val, span, self.src)?;
                let segs = a.get_num("segs", 1, Some(40.0), span, self.src)? as usize;
                self.finalize_primitive(Mesh::make_lathe(&pts, segs), 60.0, None, None, &a, span)
            }
            "extrude" => {
                let pts_val = a
                    .get_val("points", 0)
                    .ok_or_else(|| make_err(self.src, span, "extrude requires points=[[x, y], ...]".into()))?;
                let pts = parse_points_2d(pts_val, span, self.src)?;
                let h = a.get_num("h", 1, None, span, self.src).or_else(|_| a.get_num("height", 1, Some(0.1), span, self.src))?;
                let bevel = a.get_num("bevel", 2, Some(0.0), span, self.src)?;
                let segs = a.get_num("segs", 3, Some(3.0), span, self.src)? as usize;
                let has_sculpt = ["profile", "layers", "inset", "hollow", "wall", "carve", "carve_depth", "bevel_style", "subdiv"]
                    .iter()
                    .any(|k| a.named.contains_key(*k));
                if has_sculpt {
                    let mut ecfg = crate::mesh::ExtrudeSculptConfig::default();
                    ecfg.depth = h;
                    ecfg.bevel = bevel;
                    ecfg.bevel_segs = segs.clamp(1, 8);
                    if let Some(v) = a.named.get("profile") { ecfg.profile = v.as_str(span, self.src)?.to_lowercase(); }
                    if let Some(v) = a.named.get("layers") { ecfg.layers = (v.as_num(span, self.src)? as usize).clamp(1, 6); }
                    if let Some(v) = a.named.get("inset") { ecfg.inset = v.as_num(span, self.src)?; }
                    if let Some(v) = a.named.get("bevel_style") { ecfg.bevel_style = v.as_str(span, self.src)?.to_lowercase(); }
                    if let Some(v) = a.named.get("hollow") { ecfg.hollow = v.as_bool(span, self.src)?; }
                    if let Some(v) = a.named.get("wall") { ecfg.wall_thickness = v.as_num(span, self.src)?; }
                    if let Some(v) = a.named.get("carve") { ecfg.carve_pattern = v.as_str(span, self.src)?.to_lowercase(); }
                    if let Some(v) = a.named.get("carve_depth") { ecfg.carve_depth = v.as_num(span, self.src)?; }
                    if let Some(v) = a.named.get("subdiv") { ecfg.subdivisions = (v.as_num(span, self.src)? as usize).clamp(1, 6); }
                    self.finalize_primitive(Mesh::make_sculpted_extrude(&pts, &ecfg), 40.0, None, None, &a, span)
                } else {
                    self.finalize_primitive(Mesh::make_extrude_bevel(&pts, h, bevel, segs), 38.0, None, None, &a, span)
                }
            }
            "ribbon" => {
                let pts_val = a
                    .get_val("points", 0)
                    .ok_or_else(|| make_err(self.src, span, "ribbon requires points=[[x, y], ...]".into()))?;
                let pts = parse_points_2d(pts_val, span, self.src)?;
                let width = a.get_num("width", 1, Some(0.008), span, self.src)?;
                let h = a.get_num("h", 2, Some(0.006), span, self.src)?;
                self.finalize_primitive(Mesh::make_contour_ribbon(&pts, width, h), 35.0, None, None, &a, span)
            }
            "mesh" => {
                let verts_val = a
                    .get_val("verts", 0)
                    .ok_or_else(|| make_err(self.src, span, "mesh requires verts=[[x,y,z],...]".into()))?;
                let faces_val = a
                    .get_val("faces", 1)
                    .ok_or_else(|| make_err(self.src, span, "mesh requires faces=[[i,j,k],...]".into()))?;
                let verts = match verts_val {
                    Val::List(items) => {
                        let mut v = Vec::with_capacity(items.len());
                        for it in items {
                            v.push(it.as_vec3(span, self.src)?);
                        }
                        v
                    }
                    _ => return Err(make_err(self.src, span, "mesh verts must be a list".into())),
                };
                let mut tris = Vec::new();
                match faces_val {
                    Val::List(items) => {
                        for it in items {
                            if let Val::List(f) = it {
                                if f.len() < 3 {
                                    continue;
                                }
                                let mut idx = Vec::with_capacity(f.len());
                                for fi in f {
                                    let id = fi.as_num(span, self.src)? as usize;
                                    if id >= verts.len() {
                                        return Err(make_err(self.src, span, format!("face index {} out of bounds ({} verts)", id, verts.len())));
                                    }
                                    idx.push(id as u32);
                                }
                                for k in 1..idx.len() - 1 {
                                    tris.push([idx[0], idx[k], idx[k + 1]]);
                                }
                            }
                        }
                    }
                    _ => return Err(make_err(self.src, span, "mesh faces must be a list".into())),
                }
                Ok(Val::Mesh(Mesh { verts, tris, is_sheet: false }, None, 35.0, None))
            }

            // Functional CSG & merge
            "union" => {
                if a.pos.is_empty() {
                    return Err(make_err(self.src, span, "union requires at least 1 shape".into()));
                }
                let (mut acc, mat, sa) = a.pos[0].as_mesh(span, self.src)?;
                for item in &a.pos[1..] {
                    let (other, _, _) = item.as_mesh(span, self.src)?;
                    acc = csg_union(&acc, &other);
                }
                Ok(Val::Mesh(acc, mat, sa, None))
            }
            "sub" | "subtract" | "cut" | "difference" => {
                if a.pos.len() < 2 {
                    return Err(make_err(self.src, span, "cut/subtract requires at least 2 shapes".into()));
                }
                let (mut acc, mat, sa) = a.pos[0].as_mesh(span, self.src)?;
                for item in &a.pos[1..] {
                    let (other, _, _) = item.as_mesh(span, self.src)?;
                    acc = csg_subtract(&acc, &other);
                }
                Ok(Val::Mesh(acc, mat, sa, None))
            }
            "intersect" | "intersection" => {
                if a.pos.len() < 2 {
                    return Err(make_err(self.src, span, "intersect requires at least 2 shapes".into()));
                }
                let (mut acc, mat, sa) = a.pos[0].as_mesh(span, self.src)?;
                for item in &a.pos[1..] {
                    let (other, _, _) = item.as_mesh(span, self.src)?;
                    acc = csg_intersect(&acc, &other);
                }
                Ok(Val::Mesh(acc, mat, sa, None))
            }
            "merge" | "combine" => {
                if a.pos.is_empty() {
                    return Err(make_err(self.src, span, "merge requires at least 1 shape".into()));
                }
                let (mut acc, mat, sa) = a.pos[0].as_mesh(span, self.src)?;
                for item in &a.pos[1..] {
                    let (other, _, _) = item.as_mesh(span, self.src)?;
                    acc.append(&other);
                }
                Ok(Val::Mesh(acc, mat, sa, None))
            }

            // Materials (supports `material("chrome", metallic=1.0, roughness=0.15)` AND `mat(...)`)
            "mat" | "material" | "pbr" => {
                let mut m = self.build_material(None, &a, span)?;
                if let Some(Val::Str(mat_name)) = a.pos.first() {
                    if !mat_name.starts_with('#') {
                        m.name = mat_name.clone();
                    }
                }
                Ok(Val::Mat(m))
            }
            "color" | "rgb" => {
                let r = a.get_num("r", 0, None, span, self.src)?;
                let g = a.get_num("g", 1, None, span, self.src)?;
                let b = a.get_num("b", 2, None, span, self.src)?;
                Ok(Val::List(vec![Val::Num(r), Val::Num(g), Val::Num(b)]))
            }
            _ => {
                // User-defined procedural geometry function
                if let Some(ufn) = self.funcs.get(name).cloned() {
                    let saved = self.vars.clone();
                    for (idx, p) in ufn.params.iter().enumerate() {
                        if let Some(v) = a.named.get(p).or_else(|| a.pos.get(idx)) {
                            self.vars.insert(p.clone(), v.clone());
                        }
                    }
                    let mut last_val = Val::Num(0.0);
                    for (si, st) in ufn.body.iter().enumerate() {
                        if si + 1 == ufn.body.len() {
                            if let Stmt::Expr(e) = st {
                                last_val = self.eval_expr(e)?;
                                break;
                            }
                        }
                        self.eval_stmt(st)?;
                    }
                    self.vars = saved;
                    return Ok(last_val);
                }
                // Check if calling a material preset as a function e.g. `gold(roughness=0.2)`
                if let Some(preset) = Material::preset(name) {
                    return Ok(Val::Mat(self.build_material(Some(preset), &a, span)?));
                }
                Err(make_err(
                    self.src,
                    span,
                    format!("unknown function '{}'", name),
                ))
            }
        }
    }

    fn finalize_primitive(
        &self,
        mut mesh: Mesh,
        smooth_angle: f64,
        declared_name: Option<String>,
        mut mat: Option<Material>,
        a: &EvalArgs,
        span: &Span,
    ) -> Result<Val, ScriptError> {
        if let Some(v) = a.named.get("scale") {
            let s = v.as_vec3(span, self.src)?;
            mesh.transform(Mat4::scale(s.x, s.y, s.z));
        }
        if let Some(v) = a.named.get("rotation").or_else(|| a.named.get("rot")) {
            let r = v.as_vec3(span, self.src)?;
            mesh.transform(Mat4::rot_xyz(r.x, r.y, r.z));
        }
        if let Some(v) = a.named.get("position").or_else(|| a.named.get("pos")) {
            let p = v.as_vec3(span, self.src)?;
            mesh.translate(p.x, p.y, p.z);
        }
        if let Some(mv) = a.named.get("material").or_else(|| a.named.get("mat")) {
            match mv {
                Val::Mat(m) => mat = Some(m.clone()),
                Val::Str(s) => {
                    if let Some(m) = self.materials.get(s) {
                        mat = Some(m.clone());
                    } else if let Some(m) = Material::preset(s) {
                        mat = Some(m);
                    } else if s.starts_with('#') {
                        let mut m = Material::default();
                        m.albedo = parse_hex_color(s).map_err(|e| make_err(self.src, span, e))?;
                        mat = Some(m);
                    }
                }
                _ => {}
            }
        }
        Ok(Val::Mesh(mesh, mat, smooth_angle, declared_name))
    }

    fn eval_pipe(
        &mut self,
        lhs: Val,
        name: &str,
        args: &[(Option<String>, Expr)],
        span: &Span,
    ) -> Result<Val, ScriptError> {
        let a = self.eval_args(args)?;
        let (mut mesh, mut mat, mut smooth_angle) = lhs.as_mesh(span, self.src)?;

        match name {
            "move" | "translate" | "at" => {
                let (x, y, z) = if let Some(Val::List(l)) = a.pos.first() {
                    if l.len() == 3 {
                        (
                            l[0].as_num(span, self.src)?,
                            l[1].as_num(span, self.src)?,
                            l[2].as_num(span, self.src)?,
                        )
                    } else {
                        return Err(make_err(self.src, span, "move list must have 3 elements".into()));
                    }
                } else {
                    (
                        a.get_num("x", 0, Some(0.0), span, self.src)?,
                        a.get_num("y", 1, Some(0.0), span, self.src)?,
                        a.get_num("z", 2, Some(0.0), span, self.src)?,
                    )
                };
                mesh.translate(x, y, z);
            }
            "rot" | "rotate" => {
                let rx = a.get_num("x", 0, Some(0.0), span, self.src)?;
                let ry = a.get_num("y", 1, Some(0.0), span, self.src)?;
                let rz = a.get_num("z", 2, Some(0.0), span, self.src)?;
                mesh.transform(Mat4::rot_xyz(rx, ry, rz));
            }
            "rot_x" => {
                let d = a.get_num("deg", 0, None, span, self.src)?;
                mesh.transform(Mat4::rot_x(d));
            }
            "rot_y" => {
                let d = a.get_num("deg", 0, None, span, self.src)?;
                mesh.transform(Mat4::rot_y(d));
            }
            "rot_z" => {
                let d = a.get_num("deg", 0, None, span, self.src)?;
                mesh.transform(Mat4::rot_z(d));
            }
            "scale" => {
                let sx = a.get_num("x", 0, Some(1.0), span, self.src)?;
                let sy = a.get_num("y", 1, Some(sx), span, self.src)?;
                let sz = a.get_num("z", 2, Some(sx), span, self.src)?;
                mesh.transform(Mat4::scale(sx, sy, sz));
            }
            "ground" | "align_z" => {
                let z_target = a.get_num("z", 0, Some(0.0), span, self.src)?;
                let b = mesh.aabb();
                if !b.is_empty() {
                    mesh.translate(0.0, 0.0, z_target - b.min.z);
                }
            }
            "center" => {
                let b = mesh.aabb();
                if !b.is_empty() {
                    let c = b.center();
                    mesh.translate(-c.x, -c.y, -c.z);
                }
            }
            "flip" => {
                mesh.flip_normals();
            }
            "repair" => {
                mesh.weld(1e-5);
                if !mesh.is_sheet && mesh.signed_volume() < 0.0 {
                    mesh.flip_normals();
                }
            }
            // ==================== MOGRAPH MODIFIERS ====================
            "spin" => {
                let axis = a.named.get("axis").or_else(|| a.pos.first()).map(|v| v.as_str(span, self.src)).transpose()?.unwrap_or("z");
                let speed = a.get_num("speed", 1, Some(1.0), span, self.src)?;
                let dir = a.get_num("dir", 2, Some(1.0), span, self.src)?;
                let phase = a.get_num("phase", 3, Some(0.0), span, self.src)?;
                let deg = dir * (speed * self.t_val + phase) * 360.0;
                match axis {
                    "x" | "X" => mesh.transform(Mat4::rot_x(deg)),
                    "y" | "Y" => mesh.transform(Mat4::rot_y(deg)),
                    _ => mesh.transform(Mat4::rot_z(deg)),
                }
            }
            "echo" => {
                let count = (a.get_num("count", 0, Some(5.0), span, self.src)? as usize).clamp(1, 128);
                let dx = a.get_num("dx", 1, Some(0.0), span, self.src)?;
                let dy = a.get_num("dy", 2, Some(0.0), span, self.src)?;
                let dz = a.get_num("dz", 3, Some(-0.015), span, self.src)?;
                let dpos = if let Some(v) = a.named.get("offset").or_else(|| a.named.get("spacing")) {
                    v.as_vec3(span, self.src)?
                } else {
                    Vec3::new(dx, dy, dz)
                };
                let drot = if let Some(v) = a.named.get("rot").or_else(|| a.named.get("rotation")) {
                    v.as_vec3(span, self.src)?
                } else {
                    Vec3::new(
                        a.get_num("rot_x", 4, Some(0.0), span, self.src)?,
                        a.get_num("rot_y", 5, Some(0.0), span, self.src)?,
                        a.get_num("rot_z", 6, Some(0.0), span, self.src)?,
                    )
                };
                let scale = a.get_num("scale", 7, Some(1.0), span, self.src)?;
                let wave_amp = a.get_num("wave_amp", 8, Some(0.0), span, self.src)?;
                let wave_speed = a.get_num("wave_speed", 9, Some(1.0), span, self.src)?;
                mesh = mesh.make_echo(count, dpos, drot, scale, wave_amp, self.t_val * wave_speed);
            }
            "cloner" | "repeater" => {
                let mode = a
                    .named
                    .get("mode")
                    .or_else(|| a.pos.first().filter(|v| matches!(v, Val::Str(_))))
                    .map(|v| v.as_str(span, self.src))
                    .transpose()?
                    .unwrap_or("radial");
                let count = (a.get_num("count", 1, Some(6.0), span, self.src)? as usize).clamp(1, 256);
                let count_y = (a.get_num("count_y", 99, Some(1.0), span, self.src)? as usize).clamp(1, 32);
                let count_z = (a.get_num("count_z", 99, Some(1.0), span, self.src)? as usize).clamp(1, 16);
                let spacing = if let Some(v) = a.named.get("spacing") {
                    v.as_vec3(span, self.src)?
                } else {
                    Vec3::new(
                        a.get_num("dx", 99, Some(0.1), span, self.src)?,
                        a.get_num("dy", 99, Some(0.1), span, self.src)?,
                        a.get_num("dz", 99, Some(0.0), span, self.src)?,
                    )
                };
                let radius = a.get_num("radius", 2, Some(0.2), span, self.src)?;
                let rot_step = if let Some(v) = a.named.get("rot_step").or_else(|| a.named.get("rot")) {
                    v.as_vec3(span, self.src)?
                } else {
                    Vec3::ZERO
                };
                let scale_step = a.get_num("scale_step", 99, Some(1.0), span, self.src)?;
                let twist = a.get_num("twist", 99, Some(0.0), span, self.src)?;
                let align = a.named.get("align").map(|v| v.as_bool(span, self.src)).transpose()?.unwrap_or(true);
                mesh = mesh.make_cloner(mode, count, count_y, count_z, spacing, radius, rot_step, scale_step, twist, align);
            }
            "wave" | "oscillate" => {
                let axis = a.named.get("axis").map(|v| v.as_str(span, self.src)).transpose()?.unwrap_or("z");
                let driver = a.named.get("driver").or_else(|| a.named.get("dir")).map(|v| v.as_str(span, self.src)).transpose()?.unwrap_or("r");
                let amp = a.get_num("amp", 0, Some(0.015), span, self.src)?;
                let freq = a.get_num("freq", 1, Some(3.0), span, self.src)?;
                let speed = a.get_num("speed", 2, Some(1.0), span, self.src)?;
                let phase = a.get_num("phase", 3, Some(0.0), span, self.src)?;
                mesh.apply_wave(axis, driver, amp, freq, self.t_val * speed + phase);
            }
            "twist" => {
                let angle = a.get_num("angle", 0, Some(90.0), span, self.src)?;
                mesh.apply_twist(angle);
            }
            "sym_asymmetry" => {
                let blend = a.get_num("blend", 0, Some(0.0), span, self.src)?;
                let organic = a.get_num("organic", 1, Some(0.08), span, self.src)?;
                let seed = a.get_num("seed", 2, Some(42.0), span, self.src)? as u64;
                crate::geo_architect::apply_asymmetry_to_mesh(&mut mesh, blend, organic, seed);
            }
            "morph" => {
                let target_val = a
                    .get_val("target", 0)
                    .ok_or_else(|| make_err(self.src, span, "morph requires a target shape".into()))?;
                let (target_mesh, _, _) = target_val.as_mesh(span, self.src)?;
                let raw_f = a.get_num("factor", 1, Some(0.5), span, self.src)?.clamp(0.0, 1.0);
                let ease = a.named.get("ease").map(|v| v.as_str(span, self.src)).transpose()?.unwrap_or("linear");
                let f = match ease {
                    "ease_in_out" => raw_f * raw_f * (3.0 - 2.0 * raw_f),
                    "ease_in" => raw_f * raw_f * raw_f,
                    "ease_out" => 1.0 - (1.0 - raw_f).powi(3),
                    _ => raw_f,
                };
                mesh.morph_toward(&target_mesh, f);
            }
            "subdivide" => {
                let levels = (a.get_num("levels", 0, Some(1.0), span, self.src)? as usize).clamp(0, 3);
                mesh.subdivide(levels);
            }
            "tri_fx" | "trifx" | "tri_rot" | "explode" => {
                let default_behavior = if name == "explode" { "explode" } else { "spin" };
                let behavior_str = a
                    .named
                    .get("preset")
                    .or_else(|| a.named.get("behavior"))
                    .or_else(|| a.named.get("mode"))
                    .or_else(|| a.pos.first().filter(|v| matches!(v, Val::Str(_))))
                    .map(|v| v.as_str(span, self.src))
                    .transpose()?
                    .unwrap_or(default_behavior);
                let mut cfg = crate::trifx::TriFxConfig::default();
                cfg.behavior = crate::trifx::TriBehavior::from_str(behavior_str);
                cfg.seed = a.get_num("seed", 99, Some(42.0), span, self.src)?.max(0.0) as u64;
                let pct = a.get_num("pct", 99, Some(1.0), span, self.src)?;
                cfg.pct = if pct > 1.0 { (pct / 100.0).clamp(0.0, 1.0) } else { pct.clamp(0.0, 1.0) };
                cfg.angle_min = a.get_num("angle_min", 99, Some(15.0), span, self.src)?;
                cfg.angle_max = a.get_num("angle_max", 99, None, span, self.src)
                    .or_else(|_| a.get_num("angle", 1, Some(120.0), span, self.src))?;
                cfg.speed_min = a.get_num("speed_min", 99, Some(1.0), span, self.src)?;
                cfg.speed_max = a.get_num("speed_max", 99, None, span, self.src)
                    .or_else(|_| a.get_num("speed", 2, Some(1.0), span, self.src))?;
                cfg.axis = a
                    .named
                    .get("axis")
                    .map(|v| v.as_str(span, self.src))
                    .transpose()?
                    .unwrap_or("xyz")
                    .to_string();
                let pivot_str = a
                    .named
                    .get("pivot")
                    .map(|v| v.as_str(span, self.src))
                    .transpose()?
                    .unwrap_or("centroid");
                let custom_pivot = if let Some(v) = a.named.get("custom_pivot") {
                    v.as_vec3(span, self.src)?
                } else {
                    Vec3::ZERO
                };
                cfg.pivot = crate::trifx::TriPivot::from_str(pivot_str, custom_pivot);
                cfg.spacing = a.get_num("spacing", 99, Some(0.05), span, self.src)?;
                cfg.intensity = a.get_num("intensity", 0, Some(1.0), span, self.src)?.clamp(0.0, 4.0);
                cfg.phase = a.get_num("phase", 99, Some(0.0), span, self.src)?;
                cfg.seamless = a
                    .named
                    .get("seamless")
                    .map(|v| v.as_bool(span, self.src))
                    .transpose()?
                    .unwrap_or(true);
                mesh = crate::trifx::apply_tri_fx(&mesh, &cfg, self.t_val);
            }
            "shadow_catcher" => {
                let mut m = mat.unwrap_or_default();
                m.shadow_catcher = true;
                m.albedo = Vec3::new(0.04, 0.05, 0.06);
                m.roughness = 0.85;
                mat = Some(m);
            }
            "mirror" => {
                let axis = a
                    .get_val("axis", 0)
                    .map(|v| v.as_str(span, self.src))
                    .transpose()?
                    .unwrap_or("x");
                let keep = a
                    .named
                    .get("keep")
                    .map(|v| v.as_bool(span, self.src))
                    .transpose()?
                    .unwrap_or(false);
                let m = match axis {
                    "x" | "X" => Mat4::scale(-1.0, 1.0, 1.0),
                    "y" | "Y" => Mat4::scale(1.0, -1.0, 1.0),
                    "z" | "Z" => Mat4::scale(1.0, 1.0, -1.0),
                    _ => return Err(make_err(self.src, span, "mirror axis must be 'x', 'y', or 'z'".into())),
                };
                if keep {
                    let mirrored = mesh.transformed(m);
                    mesh.append(&mirrored);
                } else {
                    mesh.transform(m);
                }
            }
            "array" => {
                let count = (a.get_num("count", 0, Some(2.0), span, self.src)? as usize).clamp(1, 200);
                let dx = a.get_num("dx", 1, Some(0.0), span, self.src)?;
                let dy = a.get_num("dy", 2, Some(0.0), span, self.src)?;
                let dz = a.get_num("dz", 3, Some(0.0), span, self.src)?;
                let mut copies = Vec::with_capacity(count);
                for i in 0..count {
                    let mut c = mesh.clone();
                    c.translate(dx * i as f64, dy * i as f64, dz * i as f64);
                    copies.push(c);
                }
                mesh = Mesh::merge_all(&copies);
            }
            "radial" => {
                let count = (a.get_num("count", 0, Some(6.0), span, self.src)? as usize).clamp(1, 200);
                let radius = a.get_num("radius", 1, Some(0.0), span, self.src)?;
                let mut copies = Vec::with_capacity(count);
                for i in 0..count {
                    let deg = 360.0 * (i as f64) / (count as f64);
                    let mut c = mesh.clone();
                    if radius.abs() > 1e-9 {
                        c.translate(radius, 0.0, 0.0);
                    }
                    c.transform(Mat4::rot_z(deg));
                    copies.push(c);
                }
                mesh = Mesh::merge_all(&copies);
            }
            "union" | "add" => {
                let other_val = a
                    .get_val("other", 0)
                    .ok_or_else(|| make_err(self.src, span, "union requires a shape argument".into()))?;
                let (other, _, _) = other_val.as_mesh(span, self.src)?;
                mesh = csg_union(&mesh, &other);
            }
            "cut" | "sub" | "subtract" => {
                let other_val = a
                    .get_val("other", 0)
                    .ok_or_else(|| make_err(self.src, span, "cut requires a shape argument".into()))?;
                let (other, _, _) = other_val.as_mesh(span, self.src)?;
                mesh = csg_subtract(&mesh, &other);
            }
            "intersect" => {
                let other_val = a
                    .get_val("other", 0)
                    .ok_or_else(|| make_err(self.src, span, "intersect requires a shape argument".into()))?;
                let (other, _, _) = other_val.as_mesh(span, self.src)?;
                mesh = csg_intersect(&mesh, &other);
            }
            "merge" => {
                let other_val = a
                    .get_val("other", 0)
                    .ok_or_else(|| make_err(self.src, span, "merge requires a shape argument".into()))?;
                let (other, _, _) = other_val.as_mesh(span, self.src)?;
                mesh.append(&other);
            }
            "smooth" => {
                smooth_angle = a.get_num("angle", 0, Some(60.0), span, self.src)?.clamp(0.0, 180.0);
            }
            "flat" => {
                smooth_angle = 0.0;
            }
            "mat" | "material" => {
                if a.pos.len() == 1 && a.named.is_empty() {
                    match &a.pos[0] {
                        Val::Mat(m) => mat = Some(m.clone()),
                        Val::Str(s) => {
                            if let Some(m) = self.materials.get(s) {
                                mat = Some(m.clone());
                            } else if let Some(m) = Material::preset(s) {
                                mat = Some(m);
                            } else if s.starts_with('#') {
                                let mut m = mat.unwrap_or_default();
                                m.albedo = parse_hex_color(s).map_err(|e| make_err(self.src, span, e))?;
                                mat = Some(m);
                            } else {
                                return Err(make_err(self.src, span, format!("unknown material '{}'", s)));
                            }
                        }
                        _ => mat = Some(self.build_material(mat, &a, span)?),
                    }
                } else {
                    mat = Some(self.build_material(mat, &a, span)?);
                }
            }
            _ => {
                // Allow piping directly into a material preset name: `sphere(0.1) | gold` or `| glass(ior=1.6)`
                if let Some(preset) = Material::preset(name) {
                    mat = Some(self.build_material(Some(preset), &a, span)?);
                } else if let Some(existing) = self.materials.get(name).cloned() {
                    mat = Some(self.build_material(Some(existing), &a, span)?);
                } else {
                    return Err(make_err(
                        self.src,
                        span,
                        format!("unknown pipe operation '{}'", name),
                    ));
                }
            }
        }
        let declared_name = if let Val::Mesh(_, _, _, ref dn) = lhs {
            dn.clone()
        } else {
            None
        };
        Ok(Val::Mesh(mesh, mat, smooth_angle, declared_name))
    }

    fn build_material(
        &self,
        base: Option<Material>,
        a: &EvalArgs,
        span: &Span,
    ) -> Result<Material, ScriptError> {
        let mut m = base.unwrap_or_default();
        if let Some(p) = a.named.get("preset").or_else(|| a.pos.first()) {
            if let Val::Str(s) = p {
                if let Some(pm) = self.materials.get(s) {
                    m = pm.clone();
                } else if let Some(pm) = Material::preset(s) {
                    m = pm;
                } else if s.starts_with('#') {
                    m.albedo = parse_hex_color(s).map_err(|e| make_err(self.src, span, e))?;
                }
            } else if let Val::Mat(pm) = p {
                m = pm.clone();
            } else if let Val::List(_) = p {
                m.albedo = p.as_color(span, self.src)?;
            }
        }
        if let Some(v) = a.named.get("color").or_else(|| a.named.get("albedo")) {
            m.albedo = v.as_color(span, self.src)?;
        }
        if let Some(v) = a.get_opt_num("metallic", None, span, self.src)?.or(a.get_opt_num("metal", None, span, self.src)?) {
            m.metallic = v.clamp(0.0, 1.0);
        }
        if let Some(v) = a.get_opt_num("roughness", None, span, self.src)?.or(a.get_opt_num("rough", None, span, self.src)?) {
            m.roughness = v.clamp(0.005, 1.0);
        }
        if let Some(v) = a.get_opt_num("transmission", None, span, self.src)?.or(a.get_opt_num("glass", None, span, self.src)?) {
            m.transmission = v.clamp(0.0, 1.0);
        }
        if let Some(v) = a.get_opt_num("ior", None, span, self.src)? {
            m.ior = v.clamp(1.0, 3.5);
        }
        if let Some(v) = a.named.get("absorption").or_else(|| a.named.get("tint")) {
            m.absorption = v.as_vec3(span, self.src)?;
        }
        if let Some(v) = a.get_opt_num("clearcoat", None, span, self.src)?.or(a.get_opt_num("coat", None, span, self.src)?) {
            m.clearcoat = v.clamp(0.0, 1.0);
        }
        if let Some(v) = a.get_opt_num("clearcoat_roughness", None, span, self.src)? {
            m.clearcoat_roughness = v.clamp(0.005, 1.0);
        }
        if let Some(v) = a.named.get("emit").or_else(|| a.named.get("emission")) {
            let e = v.as_color(span, self.src)?;
            let strength = a.get_num("emit_strength", 99, Some(1.0), span, self.src)?;
            m.emission = e * strength;
        }
        if let Some(v) = a.get_opt_num("subsurface", None, span, self.src)?.or(a.get_opt_num("sss", None, span, self.src)?) {
            m.subsurface = v.clamp(0.0, 1.0);
        }
        if let Some(v) = a.get_opt_num("bump", None, span, self.src)? {
            m.bump_strength = v.clamp(0.0, 1.0);
        }
        if let Some(v) = a.get_opt_num("bump_scale", None, span, self.src)? {
            m.bump_scale = v.max(0.1);
        }
        if let Some(v) = a.named.get("shadow_catcher") {
            m.shadow_catcher = v.as_bool(span, self.src)?;
        }
        if let Some(tex) = a.named.get("tex").or_else(|| a.named.get("texture")) {
            let tname = tex.as_str(span, self.src)?;
            let c2 = if let Some(v) = a.named.get("color2") {
                v.as_color(span, self.src)?
            } else {
                m.albedo * 0.35
            };
            let scale = a.get_num("tex_scale", 99, Some(6.0), span, self.src)?;
            m.texture = match tname {
                "checker" => Texture::Checker { color2: c2, scale },
                "wood" => Texture::Wood { color2: c2, scale },
                "marble" => Texture::Marble { color2: c2, scale },
                "noise" => Texture::Noise { color2: c2, scale },
                "brushed" => Texture::Brushed { color2: c2, scale },
                "energy" | "lines" | "pulse" => {
                    let line_color = if let Some(v) = a.named.get("line_color").or_else(|| a.named.get("color2")) {
                        v.as_color(span, self.src)?
                    } else {
                        Vec3::new(0.15, 1.0, 0.45)
                    };
                    let density = a.get_num("line_density", 99, Some(14.0), span, self.src)?;
                    let thickness = a.get_num("line_thickness", 99, Some(0.22), span, self.src)?;
                    let speed = a.get_num("line_speed", 99, Some(1.0), span, self.src)?;
                    let glow = a.get_num("glow", 99, Some(6.0), span, self.src)?;
                    let phase_off = a.get_num("line_phase", 99, Some(0.0), span, self.src)?;
                    let mode = if tname == "pulse" { 1 } else { 0 };
                    Texture::EnergyLines {
                        line_color,
                        density,
                        thickness,
                        phase: self.t_val * speed + phase_off,
                        glow,
                        mode,
                    }
                }
                "none" => Texture::None,
                _ => return Err(make_err(self.src, span, format!("unknown texture '{}'", tname))),
            };
        }
        Ok(m)
    }
}

fn extract_opt_name(a: &EvalArgs) -> (Option<String>, usize) {
    if let Some(Val::Str(s)) = a.pos.first() {
        (Some(s.clone()), 1)
    } else if let Some(Val::Str(s)) = a.named.get("name") {
        (Some(s.clone()), 0)
    } else {
        (None, 0)
    }
}

fn parse_points_2d(val: &Val, span: &Span, src: &str) -> Result<Vec<(f64, f64)>, ScriptError> {
    match val {
        Val::List(items) => {
            let mut pts = Vec::with_capacity(items.len());
            for it in items {
                if let Val::List(pair) = it {
                    if pair.len() == 2 {
                        pts.push((pair[0].as_num(span, src)?, pair[1].as_num(span, src)?));
                        continue;
                    }
                }
                return Err(make_err(src, span, "points must be a list of [a, b] pairs".into()));
            }
            Ok(pts)
        }
        _ => Err(make_err(src, span, "points must be a list of [a, b] pairs".into())),
    }
}

#[allow(dead_code)]
pub fn eval_script(src: &str, base_dir: Option<&Path>) -> Result<Scene, ScriptError> {
    eval_script_at(src, base_dir, 0.0, 0, 0.0)
}

pub fn eval_script_at(
    src: &str,
    base_dir: Option<&Path>,
    t: f64,
    frame: usize,
    time: f64,
) -> Result<Scene, ScriptError> {
    eval_script_with_overrides(src, base_dir, t, frame, time, &HashMap::new())
}

pub fn eval_script_with_overrides(
    src: &str,
    base_dir: Option<&Path>,
    t: f64,
    frame: usize,
    time: f64,
    overrides: &HashMap<String, f64>,
) -> Result<Scene, ScriptError> {
    let tokens = tokenize(src)?;
    let mut parser = Parser { src, tokens, pos: 0 };
    let stmts = parser.parse_program()?;
    let mut eval = Evaluator::new(src, base_dir, t, frame, time, overrides.clone());
    eval.eval_stmts(&stmts)?;
    Ok(eval.scene)
}
