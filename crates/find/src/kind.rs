use crate::{pcode, sizes::word, string, Result};
use std::path::Path;
use toml::{Table, Value};

fn contains(b: &[u8], s: &str) -> bool {
    !s.is_empty() && b.windows(s.len()).any(|w| w.eq_ignore_ascii_case(s.as_bytes()))
}

fn signature(b: &[u8], code: &str) -> Result<Option<usize>> {
    let pattern = code
        .split_whitespace()
        .map(|token| {
            if token == "??" {
                Ok(None)
            } else {
                u8::from_str_radix(token, 16)
                    .map(Some)
                    .map_err(|_| format!("bad signature byte {token}"))
            }
        })
        .collect::<Result<Vec<_>>>()?;
    if pattern.is_empty() || pattern.iter().all(Option::is_none) {
        return Err("empty signature".into());
    }
    Ok(b.windows(pattern.len())
        .position(|w| w.iter().zip(&pattern).all(|(&v, p)| p.is_none_or(|t| v == t))))
}

pub fn find(files: &Path, q: &Table) -> Result<Table> {
    let mut result = Table::new();
    let mut paths = std::fs::read_dir(files)
        .map_err(|e| e.to_string())?
        .map(|p| p.map(|e| e.path()).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    let mut mouse = false;
    let mut script = false;
    let mut native = false;
    let mut bits = std::collections::BTreeSet::new();
    let mut family = vec![];
    let mut compiler = vec![];
    let mut evidence = vec![];
    let mut frames = 0;
    let mut returns = 0;
    let only = string(q, "file");
    for path in paths {
        let file = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_uppercase();
        if !path.is_file() || (!only.is_empty() && !file.eq_ignore_ascii_case(only)) {
            continue;
        }
        let bytes = game::read(&path)?;
        if pcode::detected(&bytes) {
            script = true;
            family.push("UCSD p-System".to_string());
            compiler.push("UCSD Pascal".to_string());
            evidence.push(format!("{file} contains p-code procedures"));
            bits.insert("16");
        }
        let mz = bytes.starts_with(b"MZ") || bytes.starts_with(b"ZM");
        let skip = if mz { word(&bytes, 8).unwrap_or(0) * 16 } else { 0 };
        let lead = if ext == "COM" && !mz { 256 } else { 0 };
        let location = |at: usize| {
            if (mz && at >= skip) || ext == "COM" {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                session::Place::new(&stem, (at.saturating_sub(skip) + lead) as u32).to_string()
            } else {
                format!("{file}+{at:05X}")
            }
        };
        if let Some(masks) = q.get("signatures").and_then(Value::as_array) {
            for row in masks {
                let row = row.as_table().ok_or("expected signature table")?;
                if let Some(i) = signature(&bytes, string(row, "bytes"))? {
                    let name = string(row, "name").to_string();
                    evidence.push(format!("{} bytes match {name}", location(i)));
                    match string(row, "type") {
                        "compiler" => compiler.push(name),
                        "script" => {
                            script = true;
                            family.push(name)
                        }
                        "engine" => family.push(name),
                        _ => return Err("signature type must be compiler, script or engine".into()),
                    }
                }
            }
        }
        if !mz && ext != "COM" {
            continue;
        }
        native = true;
        let newer = bytes
            .get(60..64)
            .and_then(|b| bytes.get(u32::from_le_bytes(b.try_into().ok()?) as usize..))
            .unwrap_or_default();
        let protected = mz
            && (newer.starts_with(b"PE\0\0")
                || newer.starts_with(b"LE")
                || newer.starts_with(b"LX")
                || contains(&bytes, "DOS/4G")
                || contains(&bytes, "GO32")
                || contains(&bytes, "CauseWay"));
        bits.insert(if protected { "32" } else { "16" });
        let code = bytes.get(skip..).unwrap_or_default();
        if let Some(at) = code.windows(2).position(|w| w == [0xcd, 0x33]) {
            mouse = true;
            evidence.push(format!("{} INT 33h bytes", location(at + skip)));
        }
        frames += code
            .windows(3)
            .filter(|w| matches!(*w, [0x55, 0x8b, 0xec] | [0x55, 0x89, 0xe5]))
            .count();
        returns += code.iter().filter(|&&b| matches!(b, 0xc3 | 0xcb)).count();
        for (label, markers) in [
            ("Borland", &["Borland", "Turbo Pascal", "Turbo C++"][..]),
            ("Watcom", &["Watcom", "WATCOM C"]),
            ("Microsoft C", &["Microsoft C ", "Microsoft (R) C", "Microsoft QuickC"]),
            ("DJGPP", &["djgpp", "go32stub"]),
            ("Lattice C", &["Lattice C"]),
        ] {
            if let Some(m) = markers.iter().find(|m| contains(code, m)) {
                compiler.push(label.into());
                evidence.push(format!("{file} contains {m}"));
            }
        }
        for (label, marker) in [
            ("AGI", "AGI Interpreter"),
            ("SCI", "SCI Interpreter"),
            ("SCUMM", "SCUMM"),
            ("Z-machine", "Z-machine"),
            ("p-System", "p-System"),
        ] {
            if contains(code, marker) {
                family.push(label.into());
                script = true;
                evidence.push(format!("{file} contains {marker}"));
            }
        }
    }
    let classify = |mut names: Vec<String>, unknown: &str| {
        names.sort();
        names.dedup();
        if names.is_empty() {
            unknown.to_owned()
        } else {
            names.join(", ")
        }
    };
    let fallback = if frames == 0 && returns > 0 {
        "possibly hand-written or packed"
    } else if frames > 3 {
        "unknown, repeated stack frames"
    } else {
        "unknown"
    };
    result.insert("compiler".into(), classify(compiler, fallback).into());
    result.insert("engine".into(), classify(family, "unknown").into());
    result.insert(
        "program".into(),
        Value::from(if script {
            "script machine"
        } else if native {
            "native x86 likely"
        } else {
            "unknown"
        }),
    );
    result.insert(
        "bits".into(),
        classify(bits.into_iter().map(str::to_string).collect(), "unknown").into(),
    );
    result.insert(
        "mouse".into(),
        Value::from(if mouse { "likely, INT 33h bytes" } else { "no direct evidence" }),
    );
    result.insert(
        "confidence".into(),
        Value::from("static signatures only, packed programs and data may mislead"),
    );
    result.insert(
        "evidence".into(),
        evidence.into_iter().map(Value::String).collect::<Vec<_>>().into(),
    );
    println!("{}", result);
    Ok(result)
}
