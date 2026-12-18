//! `kei spec` (roadmap X3): the language reference for models, followed by
//! worked proof patterns, and an agent skill that points to it. The texts
//! live in `docs/spec/` and are embedded, so the output always matches the
//! compiler that prints it (ADR 0037).

use serde_json::json;

pub const LANGUAGE: &str = include_str!("../docs/spec/kei.md");
pub const SKILL: &str = include_str!("../docs/spec/SKILL.md");

/// Complete programs that `kei verify --strict` proves (tests/cases/spec.json).
pub const PATTERNS: &[(&str, &str)] = &[
    ("01-loop-invariant.kei", include_str!("../docs/spec/patterns/01-loop-invariant.kei")),
    ("02-overflow.kei", include_str!("../docs/spec/patterns/02-overflow.kei")),
    ("03-build-array.kei", include_str!("../docs/spec/patterns/03-build-array.kei")),
    ("04-inout.kei", include_str!("../docs/spec/patterns/04-inout.kei")),
    ("05-strings.kei", include_str!("../docs/spec/patterns/05-strings.kei")),
    ("06-recursion-lemma.kei", include_str!("../docs/spec/patterns/06-recursion-lemma.kei")),
    ("07-opaque.kei", include_str!("../docs/spec/patterns/07-opaque.kei")),
    ("08-result.kei", include_str!("../docs/spec/patterns/08-result.kei")),
    ("09-map.kei", include_str!("../docs/spec/patterns/09-map.kei")),
    ("10-core-and-shell.kei", include_str!("../docs/spec/patterns/10-core-and-shell.kei")),
    ("11-function-values.kei", include_str!("../docs/spec/patterns/11-function-values.kei")),
];

/// The whole text: the reference, then each pattern as a complete file.
pub fn text() -> String {
    let mut s = String::from(LANGUAGE.trim_end());
    s.push_str("\n\n## Proof patterns\n\nEach pattern is a complete file that `kei verify --strict` proves. Its first comment says when to use it.\n");
    for (name, src) in PATTERNS {
        s.push_str(&format!("\n### {name}\n\n```kei\n{}\n```\n", src.trim_end()));
    }
    s
}

pub fn cmd(args: &[String]) -> i32 {
    let skill = args.iter().any(|a| a == "--skill");
    if args.iter().any(|a| a == "--json") {
        let patterns: Vec<_> = PATTERNS.iter().map(|(n, s)| json!({"name": n, "source": s})).collect();
        let v = if skill { json!({"skill": SKILL}) } else { json!({"language": LANGUAGE, "patterns": patterns}) };
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else if skill {
        print!("{SKILL}");
    } else {
        println!("{}", text());
    }
    0
}
