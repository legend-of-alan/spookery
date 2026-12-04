//! Reading the text of a number into its syntax tree, refusing what can never be a value.

use crate::game::pack_defs;
use crate::game::pack_defs::expr::{BinOp, Expr, Func, Keep};

impl Expr {
    /// Parse one expression. A literal zero divisor, a dice group with no dice or faces, more than
    /// `MAX_DICE` dice and a literal past `i64::MAX` fail here.
    pub(crate) fn parse(text: &str) -> Result<Expr, String> {
        let mut parser = Parser {
            text,
            byte_index: 0,
        };
        parser.skip_whitespace();
        if parser.is_at_end() {
            return Err(parser.build_not_a_number_message());
        }
        let expr = parser.read_expr()?;
        parser.skip_whitespace();
        if !parser.is_at_end() {
            return Err(parser.build_not_a_number_message());
        }
        if divides_by_zero(&expr) {
            return Err(format!("expression '{text}' divides by zero"));
        }
        Ok(expr)
    }
}

fn divides_by_zero(expr: &Expr) -> bool {
    match expr {
        Expr::Binary {
            op: BinOp::Div,
            right,
            ..
        } if matches!(right.as_ref(), Expr::Num(0)) => true,
        Expr::Binary { left, right, .. } | Expr::Call { left, right, .. } => {
            divides_by_zero(left) || divides_by_zero(right)
        }
        Expr::Neg(inner) => divides_by_zero(inner),
        _ => false,
    }
}

/// Most dice one group may roll. A larger count is almost always a typo.
const MAX_DICE: u32 = 1000;

struct Parser<'t> {
    text: &'t str,
    byte_index: usize,
}

impl Parser<'_> {
    fn read_expr(&mut self) -> Result<Expr, String> {
        let mut left = self.read_term()?;
        loop {
            self.skip_whitespace();
            let op = if self.eat('+') {
                BinOp::Add
            } else if self.eat('-') {
                BinOp::Sub
            } else {
                return Ok(left);
            };
            let right = self.read_term()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
    }

    fn read_term(&mut self) -> Result<Expr, String> {
        let mut left = self.read_unary()?;
        loop {
            self.skip_whitespace();
            let op = if self.eat('*') {
                BinOp::Mul
            } else if self.eat('/') {
                BinOp::Div
            } else {
                return Ok(left);
            };
            let right = self.read_unary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
    }

    fn read_unary(&mut self) -> Result<Expr, String> {
        self.skip_whitespace();
        if self.eat('-') {
            let inner = self.read_unary()?;
            return Ok(Expr::Neg(Box::new(inner)));
        }
        self.read_primary()
    }

    fn read_primary(&mut self) -> Result<Expr, String> {
        self.skip_whitespace();
        if self.eat('(') {
            let inner = self.read_expr()?;
            self.eat_closing_parenthesis()?;
            return Ok(inner);
        }
        if self.peek().is_ascii_digit() {
            return self.read_number_or_dice();
        }
        if self.peek().is_ascii_alphabetic() || self.peek() == '_' {
            return self.read_call_or_id();
        }
        Err(self.build_not_a_number_message())
    }

    fn read_number_or_dice(&mut self) -> Result<Expr, String> {
        let n = self.read_digits()?;
        if self.eat('d') {
            let sides = self.read_digits()?;
            let keep = self.read_keep()?;
            if n == 0 || sides == 0 || sides > u64::from(u32::MAX) {
                return Err(format!("expression '{}' rolls no dice", self.text));
            }
            if n > u64::from(MAX_DICE) {
                return Err(format!(
                    "expression '{}' rolls more than {MAX_DICE} dice",
                    self.text
                ));
            }
            return Ok(Expr::Dice {
                count: n as u32,
                sides: sides as u32,
                keep,
            });
        }
        if n > i64::MAX as u64 {
            return Err(self.build_not_a_number_message());
        }
        Ok(Expr::Num(n as i64))
    }

    fn read_keep(&mut self) -> Result<Option<Keep>, String> {
        if self.starts_with("kh1") {
            self.byte_index += 3;
            Ok(Some(Keep::High))
        } else if self.starts_with("kl1") {
            self.byte_index += 3;
            Ok(Some(Keep::Low))
        } else if self.peek() == 'k' {
            Err(self.build_not_a_number_message())
        } else {
            Ok(None)
        }
    }

    fn read_call_or_id(&mut self) -> Result<Expr, String> {
        let start = self.byte_index;
        let word = self.read_ident()?;
        self.skip_whitespace();
        if (word == "min" || word == "max") && self.eat('(') {
            let func = if word == "min" { Func::Min } else { Func::Max };
            let left = self.read_expr()?;
            self.skip_whitespace();
            if !self.eat(',') {
                return Err(self.build_not_a_number_message());
            }
            let right = self.read_expr()?;
            self.eat_closing_parenthesis()?;
            return Ok(Expr::Call {
                func,
                left: Box::new(left),
                right: Box::new(right),
            });
        }
        if (word == "high" || word == "low") && self.eat('(') {
            let keep = if word == "low" { Keep::Low } else { Keep::High };
            self.skip_whitespace();
            let id = self.read_ident()?;
            self.eat_closing_parenthesis()?;
            return Ok(Expr::Let {
                id,
                keep: Some(keep),
            });
        }
        self.byte_index = start;
        while self.peek().is_ascii_alphanumeric() || matches!(self.peek(), '_' | ':' | '.') {
            self.byte_index += 1;
        }
        let entity_and_meter_id = &self.text[start..self.byte_index];
        if entity_and_meter_id == word {
            return Ok(Expr::Let {
                id: word,
                keep: None,
            });
        }
        let Some((entity, meter_id)) = entity_and_meter_id.rsplit_once('.') else {
            return Err(self.build_not_a_number_message());
        };
        if !meter_id.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '_')
            || meter_id.contains(':')
        {
            return Err(self.build_not_a_number_message());
        }
        let of = match pack_defs::grammar::Object::parse(entity)? {
            pack_defs::grammar::Object::Path(_) => {
                return Err(format!("'{entity}' is a path, which has no meters"))
            }
            of => of,
        };
        Ok(Expr::Meter {
            of,
            id: meter_id.to_string(),
            file_location: None,
        })
    }

    fn read_digits(&mut self) -> Result<u64, String> {
        let start = self.byte_index;
        if !self.peek().is_ascii_digit() {
            return Err(self.build_not_a_number_message());
        }
        while self.peek().is_ascii_digit() {
            self.byte_index += 1;
        }
        self.text[start..self.byte_index]
            .parse::<u64>()
            .map_err(|_| self.build_not_a_number_message())
    }

    fn read_ident(&mut self) -> Result<String, String> {
        let start = self.byte_index;
        let ch = self.peek();
        if !(ch.is_ascii_alphabetic() || ch == '_') {
            return Err(self.build_not_a_number_message());
        }
        self.byte_index += 1;
        while self.peek().is_ascii_alphanumeric() || self.peek() == '_' {
            self.byte_index += 1;
        }
        Ok(self.text[start..self.byte_index].to_string())
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_whitespace() {
            let ch = self.peek();
            self.byte_index += ch.len_utf8();
        }
    }

    /// Skip whitespace and eat the `)` that closes a group or a call, or refuse the expression.
    fn eat_closing_parenthesis(&mut self) -> Result<(), String> {
        self.skip_whitespace();
        if self.eat(')') {
            Ok(())
        } else {
            Err(self.build_not_a_number_message())
        }
    }

    fn eat(&mut self, want: char) -> bool {
        if self.peek() == want {
            self.byte_index += want.len_utf8();
            true
        } else {
            false
        }
    }

    fn starts_with(&self, prefix: &str) -> bool {
        self.text[self.byte_index..].starts_with(prefix)
    }

    fn peek(&self) -> char {
        self.text[self.byte_index..].chars().next().unwrap_or('\0')
    }

    fn is_at_end(&self) -> bool {
        self.byte_index >= self.text.len()
    }

    fn build_not_a_number_message(&self) -> String {
        format!("expression '{}' is not a number", self.text)
    }
}
