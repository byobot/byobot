//! JSON numbers as the Python core reads them: a literal with no fraction or exponent is an exact
//! integer of any size, anything else a float, and the two compare exactly.

use std::cmp::Ordering;

use num_bigint::BigInt;
use num_traits::FromPrimitive;
use serde_json::{Number, Value};

#[derive(Clone, Debug)]
pub enum Num {
    Int(BigInt),
    Float(f64),
}

/// Too large to be a float, where Python raises `OverflowError`.
#[derive(Debug, PartialEq, Eq)]
pub struct Overflow;

impl Num {
    pub fn of(n: &Number) -> Num {
        let text = n.to_string();
        match text.parse::<BigInt>() {
            Ok(i) if !text.contains(['.', 'e', 'E']) => Num::Int(i),
            _ => Num::Float(text.parse().expect("a JSON number reads as a float")),
        }
    }

    /// The value if it's a number, and not a bool.
    pub fn from_value(v: &Value) -> Option<Num> {
        match v {
            Value::Number(n) => Some(Num::of(n)),
            _ => None,
        }
    }

    pub fn to_f64(&self) -> Result<f64, Overflow> {
        match self {
            Num::Float(x) => Ok(*x),
            Num::Int(i) => match i.to_string().parse::<f64>() {
                Ok(x) if x.is_finite() => Ok(x),
                _ => Err(Overflow),
            },
        }
    }

    /// Whether `x == int(x)`.
    pub fn is_integral(&self) -> Result<bool, Overflow> {
        match self {
            Num::Int(_) => Ok(true),
            Num::Float(x) if x.is_finite() => Ok(x.fract() == 0.0),
            Num::Float(_) => Err(Overflow),
        }
    }

    pub fn mul(&self, other: &Num) -> Result<Num, Overflow> {
        Ok(match (self, other) {
            (Num::Int(a), Num::Int(b)) => Num::Int(a * b),
            _ => Num::Float(self.to_f64()? * other.to_f64()?),
        })
    }

    pub fn to_value(&self) -> Value {
        match self {
            Num::Int(i) => serde_json::from_str(&i.to_string()).expect("an integer is JSON"),
            Num::Float(x) => Number::from_f64(*x).map_or(Value::Null, Value::Number),
        }
    }
}

impl Ord for Num {
    fn cmp(&self, other: &Num) -> Ordering {
        match (self, other) {
            (Num::Int(a), Num::Int(b)) => a.cmp(b),
            (Num::Float(a), Num::Float(b)) => a.partial_cmp(b).expect("JSON has no NaN"),
            (Num::Int(a), Num::Float(b)) => int_vs_float(a, *b),
            (Num::Float(a), Num::Int(b)) => int_vs_float(b, *a).reverse(),
        }
    }
}

impl PartialOrd for Num {
    fn partial_cmp(&self, other: &Num) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Num {
    fn eq(&self, other: &Num) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Num {}

/// Whether two JSON values are equal as Python compares them: numbers by value, `true` as 1 and `false` as 0.
pub fn same(a: &Value, b: &Value) -> bool {
    let num = |v: &Value| match v {
        Value::Bool(b) => Some(Num::Int(BigInt::from(u8::from(*b)))),
        _ => Num::from_value(v),
    };
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, x)| b.get(k).is_some_and(|y| same(x, y)))
        }
        _ => match (num(a), num(b)) {
            (Some(x), Some(y)) => x == y,
            _ => a == b,
        },
    }
}

fn int_vs_float(a: &BigInt, b: f64) -> Ordering {
    if b.is_infinite() {
        return if b > 0.0 { Ordering::Less } else { Ordering::Greater };
    }
    let floor = b.floor();
    match a.cmp(&BigInt::from_f64(floor).expect("a finite float has an integer floor")) {
        Ordering::Equal if b > floor => Ordering::Less,
        order => order,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(text: &str) -> Num {
        Num::of(&serde_json::from_str(text).unwrap())
    }

    #[test]
    fn integers_and_floats_compare_exactly() {
        assert!(num("9007199254740993") > num("9007199254740992.0"));
        assert!(num("1") == num("1.0"));
        assert!(num("-0") == num("-0.0"));
        assert!(num("2") > num("1.5") && num("1") < num("1.5") && num("-2") < num("-1.5"));
        assert!(num("1e400") > num(&"9".repeat(400)));
        assert!(num("1e30") == num("1000000000000000019884624838656"));
    }

    #[test]
    fn huge_integers_overflow_where_python_does() {
        assert_eq!(num(&"9".repeat(400)).mul(&num("0.5")).unwrap_err(), Overflow);
        assert!(num(&"9".repeat(400)).mul(&num("2")).is_ok());
        assert_eq!(num("1e400").is_integral(), Err(Overflow));
        assert_eq!(num("2.5").is_integral(), Ok(false));
    }
}
