// crates/audiolib-dsp/src/formula.rs
//! Closed arithmetic grammar for designing static transfer functions.
//! Parse and evaluate only at setup, never run user code in the audio path.
use super::waveshaper::{GRID, Shape};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

/// One transfer function or two endpoints of a morph. Both share constants.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Formula {
    pub expr: String,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub vars: BTreeMap<String, f64>,
}

#[derive(Clone, Copy)]
enum Op {
    X,
    Num(f64),
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Sin,
    Cos,
    Tanh,
    Atan,
    Abs,
    Sqrt,
    Exp,
    Log,
    Soft,
    Fold,
    SignPow,
    Min,
    Max,
    Clip,
    Cheby,
    Mix,
}
impl Op {
    fn call(name: &str) -> Result<(Self, usize)> {
        use Op::*;
        Ok(match name {
            "sin" => (Sin, 1),
            "cos" => (Cos, 1),
            "tanh" => (Tanh, 1),
            "atan" => (Atan, 1),
            "abs" => (Abs, 1),
            "sqrt" => (Sqrt, 1),
            "exp" => (Exp, 1),
            "log" => (Log, 1),
            "softsign" => (Soft, 1),
            "fold" => (Fold, 1),
            "clip" => (Clip, 1),
            "spow" => (SignPow, 2),
            "min" => (Min, 2),
            "max" => (Max, 2),
            "cheby" => (Cheby, 2),
            "mix" => (Mix, 3),
            _ => bail!("unknown waveshaper function {name}"),
        })
    }
}
struct Parser<'a> {
    text: &'a str,
    oscillator: bool,
    vars: &'a BTreeMap<String, f64>,
    ops: Vec<Op>,
}
impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
        self.text = self.text.trim_start();
        self.text.as_bytes().first().copied()
    }
    fn take(&mut self, ch: u8) -> bool {
        if self.peek() != Some(ch) {
            return false;
        }
        self.text = &self.text[1..];
        true
    }
    fn expr(&mut self, min_bp: u8, depth: u8) -> Result<()> {
        ensure!(depth <= 20, "expression nesting exceeds 20");
        if self.take(b'(') {
            self.expr(0, depth + 1)?;
            ensure!(self.take(b')'), "expected )");
        } else if self.take(b'-') {
            self.expr(5, depth + 1)?;
            self.ops.push(Op::Neg);
        } else if self.peek().is_some_and(|c| c.is_ascii_digit() || c == b'.') {
            let n = self
                .text
                .bytes()
                .take_while(|c| c.is_ascii_digit() || *c == b'.')
                .count();
            let number = self.text[..n].parse::<f64>().context("invalid decimal")?;
            ensure!(number.is_finite(), "invalid numeric literal");
            self.ops.push(Op::Num(number));
            self.text = &self.text[n..];
        } else {
            let n = self
                .text
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count();
            ensure!(n > 0, "expected x, number, name or parenthesis");
            let name = &self.text[..n];
            self.text = &self.text[n..];
            let value = match name {
                "x" => Op::X,
                "phase" if self.oscillator => Op::X,
                "pi" => Op::Num(PI),
                "tau" => Op::Num(TAU),
                _ if self.take(b'(') => {
                    let (op, argc) = Op::call(name)?;
                    for i in 0..argc {
                        if i != 0 {
                            ensure!(self.take(b','), "missing argument for {name}");
                        }
                        self.expr(0, depth + 1)?;
                    }
                    ensure!(self.take(b')'), "wrong arguments for {name}");
                    op
                }
                _ => Op::Num(
                    *self
                        .vars
                        .get(name)
                        .with_context(|| format!("unknown variable {name}"))?,
                ),
            };
            self.ops.push(value);
        }
        loop {
            let (l, r, op) = match self.peek() {
                Some(b'+') => (1, 2, Op::Add),
                Some(b'-') => (1, 2, Op::Sub),
                Some(b'*') => (3, 4, Op::Mul),
                Some(b'/') => (3, 4, Op::Div),
                Some(b'^') => (6, 6, Op::Pow),
                _ => break,
            };
            if l < min_bp {
                break;
            }
            self.text = &self.text[1..];
            self.expr(r, depth + 1)?;
            self.ops.push(op);
        }
        Ok(())
    }
}

// The parser emits exactly one stack value per complete expression. The
// instruction cap also bounds stack depth regardless of parentheses.
fn evaluate(code: &[Op], x: f64) -> Result<f64> {
    use Op::*;
    let mut stack = [0.; 128];
    let mut n = 0usize;
    for op in code {
        let v = match *op {
            X => x,
            Num(val) => val,
            Mix => {
                n -= 3;
                stack[n] + (stack[n + 1] - stack[n]) * stack[n + 2]
            }
            Add | Sub | Mul | Div | Pow | SignPow | Min | Max | Cheby => {
                n -= 2;
                let a = stack[n];
                let b = stack[n + 1];
                match op {
                    Add => a + b,
                    Sub => a - b,
                    Mul => a * b,
                    Div => a / b,
                    Pow => a.powf(b),
                    SignPow => a.signum() * a.abs().powf(b),
                    Min => a.min(b),
                    Max => a.max(b),
                    Cheby => {
                        ensure!(
                            (1.0..=32.).contains(&a) && a.fract() == 0. && b.abs() <= 1.,
                            "cheby(order 1..32, x in [-1,1])"
                        );
                        let (mut prev, mut val) = (1., b);
                        for _ in 1..a as usize {
                            (prev, val) = (val, 2. * b * val - prev);
                        }
                        val
                    }
                    _ => unreachable!(),
                }
            }
            _ => {
                n -= 1;
                let a = stack[n];
                match op {
                    Neg => -a,
                    Sin => a.sin(),
                    Cos => a.cos(),
                    Tanh => a.tanh(),
                    Atan => a.atan(),
                    Abs => a.abs(),
                    Sqrt => a.sqrt(),
                    Exp => a.exp(),
                    Log => a.ln(),
                    Soft => a / (1. + a.abs()),
                    Clip => a.clamp(-1., 1.),
                    Fold => 1. - ((a + 1.).rem_euclid(4.) - 2.).abs(),
                    _ => unreachable!(),
                }
            }
        };
        ensure!(
            v.is_finite() && v.abs() <= 1e6,
            "undefined or excessive value near x={x}"
        );
        stack[n] = v;
        n += 1;
    }
    Ok(stack[0])
}

impl Formula {
    fn parse(&self, expr: &str, oscillator: bool) -> Result<Vec<Op>> {
        ensure!(
            !expr.is_empty() && expr.is_ascii() && expr.len() <= 512,
            "use 1..512 ASCII bytes per expression"
        );
        ensure!(
            self.vars
                .iter()
                .all(|(k, v)| matches!(k.as_str(), "a" | "b" | "c" | "d") && v.abs() <= 128.),
            "use bounded constants a,b,c,d"
        );
        let mut parser = Parser {
            text: expr,
            oscillator,
            vars: &self.vars,
            ops: vec![],
        };
        parser.expr(0, 0)?;
        ensure!(
            parser.text.trim().is_empty() && parser.ops.len() <= 128,
            "extra tokens or expression too large"
        );
        Ok(parser.ops)
    }
    /// Compile once at table construction, with phase in radians.
    pub(super) fn cycle(&self, size: usize, offset: f64) -> Result<Vec<f64>> {
        ensure!(
            self.to.is_none(),
            "use distinct wavetable frames for morphing"
        );
        let code = self.parse(&self.expr, true)?;
        (0..size)
            .map(|i| evaluate(&code, TAU * (i as f64 + offset) / size as f64))
            .collect()
    }
    pub(super) fn compile(&self, expr: &str) -> Result<Shape> {
        let ops = self.parse(expr, false)?;
        let mut points = Vec::with_capacity(GRID + 1);
        let mut peak = 1f64;
        for i in 0..=GRID {
            let x = 2. * i as f64 / GRID as f64 - 1.;
            let y = evaluate(&ops, x)?;
            peak = peak.max(y.abs());
            points.push([x, y]);
        }
        for point in &mut points {
            point[1] /= peak;
        }
        let curve = Shape::grid(&points, peak)?;
        // Reject under-resolved or discontinuous designs instead of silently
        // folding the function itself onto the transfer table.
        for p in &points[..GRID] {
            let x = p[0] + 0.38196601125 * 2. / GRID as f64;
            ensure!(
                (evaluate(&ops, x)? / peak - curve.value(x)).abs() <= 0.025,
                "function changes too sharply near x={x}; reduce harmonic order or smooth the knee"
            );
        }
        Ok(curve)
    }
}
