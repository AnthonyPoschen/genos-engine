//! Repository source rules. Text rules include comments. Call rules use the Rust syntax tree.
use genos_tools::{files, root, Result, SHADERS};
use regex::Regex;
use serde::Deserialize;
use std::{collections::BTreeSet, fs, path::Path};
use syn::{
    spanned::Spanned,
    visit::{self, Visit},
    Block, Expr, ExprCall, Lit, Signature,
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    path: String,
    arg: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    id: String,
    shaders: bool,
    exclude: Vec<String>,
    regex: Vec<String>,
    calls: Vec<Call>,
    functions: Option<String>,
}
struct Check {
    rule: Rule,
    patterns: Vec<Regex>,
    scope: Option<Regex>,
}
#[derive(Default)]
struct Syntax {
    calls: Vec<(String, Option<String>, usize)>,
    functions: Vec<(String, std::ops::Range<usize>)>,
}
impl Syntax {
    fn record(&mut self, sig: &Signature, body: &Block) {
        self.functions
            .push((sig.ident.to_string(), body.span().byte_range()));
    }
}
impl<'ast> Visit<'ast> for Syntax {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.record(&f.sig, &f.block);
        visit::visit_item_fn(self, f);
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.record(&f.sig, &f.block);
        visit::visit_impl_item_fn(self, f);
    }
    fn visit_expr_call(&mut self, c: &'ast ExprCall) {
        if let Expr::Path(p) = &*c.func {
            let path = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>()
                .join("::");
            let arg = if let Some(Expr::Lit(syn::ExprLit {
                lit: Lit::Str(s), ..
            })) = c.args.first().filter(|_| c.args.len() == 1)
            {
                Some(s.value())
            } else {
                None
            };
            self.calls.push((path, arg, c.span().start().line));
        }
        visit::visit_expr_call(self, c);
    }
}
impl Check {
    fn new(rule: Rule) -> Result<Self> {
        let patterns = rule
            .regex
            .iter()
            .map(|r| Regex::new(r))
            .collect::<std::result::Result<_, _>>()?;
        let scope = rule.functions.as_deref().map(Regex::new).transpose()?;
        Ok(Self {
            rule,
            patterns,
            scope,
        })
    }
    fn hits(&self, text: &str, syntax: &Syntax) -> BTreeSet<usize> {
        let mut hits = BTreeSet::new();
        for pat in &self.patterns {
            for m in pat.find_iter(text) {
                if let Some(scope) = &self.scope {
                    if !syntax
                        .functions
                        .iter()
                        .any(|(name, range)| range.contains(&m.start()) && scope.is_match(name))
                    {
                        continue;
                    }
                }
                hits.insert(text[..m.start()].bytes().filter(|b| *b == b'\n').count() + 1);
            }
        }
        for (path, arg, line) in &syntax.calls {
            if self
                .rule
                .calls
                .iter()
                .any(|c| c.path == *path && (c.arg.is_none() || c.arg == *arg))
            {
                hits.insert(*line);
            }
        }
        hits
    }
}
fn main() -> Result<()> {
    if std::env::args().len() > 1 {
        println!("lint-source\nCheck source files and require a failing fixture for every rule in lint/source-rules.json.");
        return Ok(());
    }
    let rules: Vec<Rule> =
        serde_json::from_slice(&fs::read(root().join("lint/source-rules.json"))?)?;
    let checks = rules
        .into_iter()
        .map(Check::new)
        .collect::<Result<Vec<_>>>()?;
    let mut missing: BTreeSet<_> = checks.iter().map(|c| &c.rule.id).collect();
    if missing.len() != checks.len() || missing.is_empty() {
        return Err("empty or duplicate rule list".into());
    }
    let mut bad = false;
    let mut extensions = SHADERS.to_vec();
    extensions.push("rs");
    for file in files(root(), &extensions, &[".git", "target", "genos-debug"])? {
        let name = file.strip_prefix(root())?;
        let text = fs::read_to_string(&file)?;
        let rust = file.extension().is_some_and(|e| e == "rs");
        let mut syntax = Syntax::default();
        if rust
            && checks.iter().any(|c| {
                c.rule
                    .calls
                    .iter()
                    .any(|call| text.contains(call.path.rsplit("::").next().unwrap_or_default()))
                    || c.scope.is_some() && c.patterns.iter().any(|p| p.is_match(&text))
            })
        {
            syntax.visit_file(
                &syn::parse_file(&text).map_err(|e| format!("{}: {e}", name.display()))?,
            );
        }
        for check in &checks {
            let r = &check.rule;
            if (!rust && !r.shaders) || r.exclude.iter().any(|p| name.starts_with(Path::new(p))) {
                continue;
            }
            for line in check.hits(&text, &syntax) {
                if name.starts_with("lint/fail") {
                    missing.remove(&r.id);
                } else {
                    eprintln!("{}:{line}: {}", name.display(), r.id);
                    bad = true;
                }
            }
        }
    }
    if !missing.is_empty() {
        return Err(format!("missing failing examples: {missing:?}").into());
    }
    println!("{} source rules exercised", checks.len());
    if bad {
        return Err("source scan failed".into());
    }
    Ok(())
}
