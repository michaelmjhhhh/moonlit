//! Order keys: strings that sort between two others, so an item moves by
//! changing its own key alone (a board's z-order, a 数据表's row order).
//! Port of the vendored `packages/fractional-indexing/src/index.ts` (CC0,
//! rocicorp/fractional-indexing after David Greenspan's observable notebook)
//! @ 3a317b5, as Excalidraw uses it. Errors are `Err(String)` where upstream throws.
//!
//! Keys are ASCII, so byte order is JS string order.

pub const BASE_62_DIGITS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn digit_index(digits: &[u8], c: u8) -> Option<usize> { digits.iter().position(|&d| d == c) }

/// `a` may be empty, `b` is None or non-empty, `a < b` if `b` is given; no
/// trailing zeros.
fn midpoint(a: &[u8], b: Option<&[u8]>, digits: &[u8]) -> Result<Vec<u8>, String> {
    let zero = digits[0];
    if let Some(b) = b && a >= b { return Err(format!("{} >= {}", String::from_utf8_lossy(a), String::from_utf8_lossy(b))); }
    if a.last() == Some(&zero) || b.and_then(|b| b.last()) == Some(&zero) { return Err("trailing zero".into()); }
    if let Some(b) = b {
        // remove the longest common prefix, padding `a` with zeros as we go
        let mut n = 0;
        while n < b.len() && *a.get(n).unwrap_or(&zero) == b[n] { n += 1; }
        if n > 0 {
            let mut out = b[..n].to_vec();
            out.extend(midpoint(a.get(n..).unwrap_or(&[]), Some(&b[n..]), digits)?);
            return Ok(out);
        }
    }
    // first digits (or lack of digit) are different
    let digit_a = if a.is_empty() { 0 } else { digit_index(digits, a[0]).ok_or("invalid digit")? };
    let digit_b = match b { Some(b) => digit_index(digits, b[0]).ok_or("invalid digit")?, None => digits.len() };
    if digit_b - digit_a > 1 {
        // Math.round(0.5 * (a + b))
        return Ok(vec![digits[(digit_a + digit_b).div_ceil(2)]]);
    }
    // first digits are consecutive
    if let Some(b) = b && b.len() > 1 { return Ok(b[..1].to_vec()); }
    // `b` is None or a single digit: `a`'s first digit, then the midpoint of
    // its rest and the end (midpoint('49', '5') = '4' + midpoint('9', null))
    let mut out = vec![digits[digit_a]];
    out.extend(midpoint(a.get(1..).unwrap_or(&[]), None, digits)?);
    Ok(out)
}

fn get_integer_length(head: u8) -> Result<usize, String> {
    match head {
        b'a'..=b'z' => Ok((head - b'a') as usize + 2),
        b'A'..=b'Z' => Ok((b'Z' - head) as usize + 2),
        _ => Err(format!("invalid order key head: {}", head as char)),
    }
}

fn validate_integer(int: &[u8]) -> Result<(), String> {
    if int.is_empty() || int.len() != get_integer_length(int[0])? { return Err(format!("invalid integer part of order key: {}", String::from_utf8_lossy(int))); }
    Ok(())
}

fn get_integer_part(key: &[u8]) -> Result<&[u8], String> {
    let Some(&head) = key.first() else { return Err("invalid order key head: ".into()) };
    let len = get_integer_length(head)?;
    if len > key.len() { return Err(format!("invalid order key: {}", String::from_utf8_lossy(key))); }
    Ok(&key[..len])
}

fn smallest_integer(digits: &[u8]) -> Vec<u8> { let mut v = vec![b'A']; v.extend(std::iter::repeat_n(digits[0], 26)); v }

/// `validateOrderKey` with explicit digits.
pub fn validate_order_key_with(key: &str, digits: &str) -> Result<(), String> {
    let (k, d) = (key.as_bytes(), digits.as_bytes());
    if k == smallest_integer(d).as_slice() || !k.iter().all(|c| d.contains(c)) { return Err(format!("invalid order key: {key}")); }
    // getIntegerPart rejects a bad head and a too-short key
    let i = get_integer_part(k)?;
    if k[i.len()..].last() == Some(&d[0]) { return Err(format!("invalid order key: {key}")); }
    Ok(())
}

/// `validateOrderKey`.
pub fn validate_order_key(key: &str) -> Result<(), String> { validate_order_key_with(key, BASE_62_DIGITS) }

/// None past the largest integer.
fn increment_integer(x: &[u8], digits: &[u8]) -> Result<Option<Vec<u8>>, String> {
    validate_integer(x)?;
    let head = x[0];
    let mut digs = x[1..].to_vec();
    let mut carry = true;
    for i in (0..digs.len()).rev() {
        if !carry { break; }
        let d = digit_index(digits, digs[i]).ok_or("invalid digit")? + 1;
        if d == digits.len() { digs[i] = digits[0]; } else { digs[i] = digits[d]; carry = false; }
    }
    if carry {
        if head == b'Z' { return Ok(Some(vec![b'a', digits[0]])); }
        if head == b'z' { return Ok(None); }
        let h = head + 1;
        if h > b'a' { digs.push(digits[0]); } else { digs.pop(); }
        let mut out = vec![h];
        out.extend(digs);
        return Ok(Some(out));
    }
    let mut out = vec![head];
    out.extend(digs);
    Ok(Some(out))
}

/// None below the smallest integer.
fn decrement_integer(x: &[u8], digits: &[u8]) -> Result<Option<Vec<u8>>, String> {
    validate_integer(x)?;
    let head = x[0];
    let last = *digits.last().unwrap();
    let mut digs = x[1..].to_vec();
    let mut borrow = true;
    for i in (0..digs.len()).rev() {
        if !borrow { break; }
        let d = digit_index(digits, digs[i]).ok_or("invalid digit")?;
        if d == 0 { digs[i] = last; } else { digs[i] = digits[d - 1]; borrow = false; }
    }
    if borrow {
        if head == b'a' { return Ok(Some(vec![b'Z', last])); }
        if head == b'A' { return Ok(None); }
        let h = head - 1;
        if h < b'Z' { digs.push(last); } else { digs.pop(); }
        let mut out = vec![h];
        out.extend(digs);
        return Ok(Some(out));
    }
    let mut out = vec![head];
    out.extend(digs);
    Ok(Some(out))
}

fn concat(a: &[u8], b: Vec<u8>) -> String { let mut v = a.to_vec(); v.extend(b); String::from_utf8(v).unwrap_or_default() }

/// `generateKeyBetween` with explicit digits. `a < b` when both are given;
/// None is the start / end.
pub fn generate_key_between_with(a: Option<&str>, b: Option<&str>, digits: &str) -> Result<String, String> {
    if let Some(a) = a { validate_order_key_with(a, digits)?; }
    if let Some(b) = b { validate_order_key_with(b, digits)?; }
    let d = digits.as_bytes();
    if let (Some(a), Some(b)) = (a, b) && a >= b { return Err(format!("{a} >= {b}")); }
    let Some(a) = a.map(str::as_bytes) else {
        let Some(b) = b.map(str::as_bytes) else { return Ok(format!("a{}", d[0] as char)) };
        let ib = get_integer_part(b)?;
        let fb = &b[ib.len()..];
        if ib == smallest_integer(d).as_slice() { return Ok(concat(ib, midpoint(&[], Some(fb), d)?)); }
        if ib < b { return Ok(String::from_utf8_lossy(ib).into_owned()); }
        return match decrement_integer(ib, d)? { Some(r) => Ok(String::from_utf8(r).unwrap_or_default()), None => Err("cannot decrement any more".into()) };
    };
    let ia = get_integer_part(a)?;
    let fa = &a[ia.len()..];
    let Some(b) = b.map(str::as_bytes) else {
        return Ok(match increment_integer(ia, d)? { Some(i) => String::from_utf8(i).unwrap_or_default(), None => concat(ia, midpoint(fa, None, d)?) });
    };
    let ib = get_integer_part(b)?;
    let fb = &b[ib.len()..];
    if ia == ib { return Ok(concat(ia, midpoint(fa, Some(fb), d)?)); }
    let Some(i) = increment_integer(ia, d)? else { return Err("cannot increment any more".into()) };
    if i.as_slice() < b { return Ok(String::from_utf8(i).unwrap_or_default()); }
    Ok(concat(ia, midpoint(fa, None, d)?))
}

/// `generateKeyBetween` in base 62.
pub fn generate_key_between(a: Option<&str>, b: Option<&str>) -> Result<String, String> { generate_key_between_with(a, b, BASE_62_DIGITS) }

/// `generateNKeysBetween` with explicit digits: `n` distinct sorted keys.
/// Consecutive integer keys when one end is open; short keys between two.
pub fn generate_n_keys_between_with(a: Option<&str>, b: Option<&str>, n: usize, digits: &str) -> Result<Vec<String>, String> {
    if n == 0 { return Ok(vec![]); }
    if n == 1 { return Ok(vec![generate_key_between_with(a, b, digits)?]); }
    if b.is_none() {
        let mut c = generate_key_between_with(a, b, digits)?;
        let mut out = vec![c.clone()];
        for _ in 0..n - 1 { c = generate_key_between_with(Some(&c), b, digits)?; out.push(c.clone()); }
        return Ok(out);
    }
    if a.is_none() {
        let mut c = generate_key_between_with(a, b, digits)?;
        let mut out = vec![c.clone()];
        for _ in 0..n - 1 { c = generate_key_between_with(a, Some(&c), digits)?; out.push(c.clone()); }
        out.reverse();
        return Ok(out);
    }
    let mid = n / 2;
    let c = generate_key_between_with(a, b, digits)?;
    let mut out = generate_n_keys_between_with(a, Some(&c), mid, digits)?;
    out.push(c.clone());
    out.extend(generate_n_keys_between_with(Some(&c), b, n - mid - 1, digits)?);
    Ok(out)
}

pub fn generate_n_keys_between(a: Option<&str>, b: Option<&str>, n: usize) -> Result<Vec<String>, String> { generate_n_keys_between_with(a, b, n, BASE_62_DIGITS) }
