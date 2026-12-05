//! The app's Swift types from the contract in `schema/v1`, and the library it ships from `library/activities`.
//!
//! Record kinds become payload structs (a kind built on the header gets the header's fields it allows), the
//! envelope and sync messages become structs, and `registry.json` becomes kind versions, id namespaces, settings
//! and the code registry.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::{Output, read_json, root};

const CONTRACT: &str = "apps/ios/ByobotKit/Sources/ByobotKit/Generated/Contract.swift";
const LIBRARY: &str = "apps/ios/ByobotKit/Sources/ByobotKit/Generated/Library.swift";

const FILES: [(&str, &str); 4] = [
    ("common", "common.schema.json"),
    ("records", "records.schema.json"),
    ("event", "event.schema.json"),
    ("sync", "sync.schema.json"),
];

/// Definitions that become Swift types; an empty definition is the schema's root.
const TYPES: [(&str, &str, &str); 34] = [
    ("common", "ref", "Ref"),
    ("common", "time", "RecordTime"),
    ("records", "side", "Side"),
    ("records", "activity", "ActivityPayload"),
    ("records", "location", "LocationPayload"),
    ("records", "plan", "PlanPayload"),
    ("records", "planned_effort", "PlannedEffort"),
    ("records", "block", "Block"),
    ("records", "planned_session", "PlannedSessionPayload"),
    ("records", "session", "SessionPayload"),
    ("records", "effort", "EffortPayload"),
    ("records", "observation", "ObservationPayload"),
    ("records", "overlay", "OverlayPayload"),
    ("records", "setting", "SettingPayload"),
    ("event", "", "Event"),
    ("event", "actor", "Actor"),
    ("sync", "server", "SyncServer"),
    ("sync", "device", "SyncDevice"),
    ("sync", "error", "SyncError"),
    ("sync", "hello", "SyncHello"),
    ("sync", "pair_request", "PairRequest"),
    ("sync", "pair_response", "PairResponse"),
    ("sync", "status", "SyncStatus"),
    ("sync", "events_request", "EventsRequest"),
    ("sync", "event_result", "EventResult"),
    ("sync", "events_response", "EventsResponse"),
    ("sync", "sample", "Sample"),
    ("sync", "deletion", "Deletion"),
    ("sync", "samples_request", "SamplesRequest"),
    ("sync", "samples_response", "SamplesResponse"),
    ("sync", "erased_record", "ErasedRecord"),
    ("sync", "removed_record", "RemovedRecord"),
    ("sync", "rejection", "Rejection"),
    ("sync", "version", "ConflictVersion"),
];

/// Enums and objects declared inline on a property: (file, definition, property, Swift name).
const INLINE: [(&str, &str, &str, &str); 13] = [
    ("records", "observation", "modality", "Modality"),
    ("records", "header", "status", "RecordStatus"),
    ("records", "header", "origin", "Origin"),
    ("records", "header", "links", "Links"),
    ("records", "header", "attachments", "Attachment"),
    ("records", "activity", "targets", "Targets"),
    ("records", "activity", "resistance_curve", "ResistanceCurve"),
    ("records", "overlay", "effect", "OverlayEffect"),
    ("records", "overlay", "fields", "CorrectedFields"),
    ("event", "", "record", "RecordRef"),
    ("event", "", "op", "Op"),
    ("event", "actor", "kind", "ActorKind"),
    ("sync", "event_result", "status", "EventStatus"),
];

/// Types whose `id` is not an identity (a reference's id names another record).
const NOT_IDENTIFIABLE: [&str; 4] = ["Actor", "Ref", "RecordRef", "ErasedRecord"];

/// Definitions written as an existing Swift type rather than a type of their own.
const REF_TYPES: [(&str, &str, &str); 17] = [
    ("common", "id", "String"),
    ("common", "slug", "String"),
    ("common", "activity_id", "String"),
    ("common", "uuid", "String"),
    ("common", "kind", "String"),
    ("common", "timestamp", "String"),
    ("common", "date", "String"),
    ("common", "zone", "String"),
    ("common", "hlc", "String"),
    ("common", "text", "String"),
    ("common", "name", "String"),
    ("common", "code", "String"),
    ("common", "unit", "String"),
    ("common", "metrics", "Metrics"),
    ("common", "measure", "Measure"),
    ("sync", "kind_versions", "[String: Int]"),
    ("sync", "capabilities", "[String]"),
];

const KEYWORDS: [&str; 55] = [
    "associatedtype",
    "class",
    "deinit",
    "enum",
    "extension",
    "fileprivate",
    "func",
    "import",
    "init",
    "inout",
    "internal",
    "let",
    "open",
    "operator",
    "private",
    "protocol",
    "public",
    "rethrows",
    "static",
    "struct",
    "subscript",
    "typealias",
    "var",
    "break",
    "case",
    "continue",
    "default",
    "defer",
    "do",
    "else",
    "fallthrough",
    "for",
    "guard",
    "if",
    "in",
    "repeat",
    "return",
    "switch",
    "where",
    "while",
    "as",
    "catch",
    "false",
    "is",
    "nil",
    "self",
    "Self",
    "super",
    "throw",
    "throws",
    "true",
    "try",
    "Any",
    "some",
    "any",
];

/// Where a property is declared: its schema file and definition ("" for the root).
type Owner = (String, String);

fn camel(text: &str, upper: bool) -> String {
    let out: String = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(|p| p[..1].to_uppercase() + &p[1..])
        .collect();
    if upper { out } else { out[..1].to_lowercase() + &out[1..] }
}

fn ident(name: String) -> String {
    if KEYWORDS.contains(&name.as_str()) { format!("`{name}`") } else { name }
}

fn string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
}

fn doc(text: Option<&str>, indent: &str) -> Vec<String> {
    text.filter(|t| !t.is_empty())
        .map(|t| t.lines().map(|l| format!("{indent}/// {l}").trim_end().to_string()).collect())
        .unwrap_or_default()
}

fn number(x: Option<&Value>) -> String {
    x.and_then(Value::as_f64).map_or("nil".into(), |x| format!("{x:?}"))
}

fn strs(v: &Value) -> Vec<&str> {
    v.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default()
}

fn banner(source: &str, what: &str) -> Vec<String> {
    vec![
        format!("// Generated by `cargo xtask gen` from {source}. Do not edit by hand:"),
        format!("// change {what} and run `cargo xtask gen`."),
        "//".into(),
        "// Copyright The byobot Authors. Licensed under Apache-2.0.".into(),
        String::new(),
    ]
}

struct Field {
    json: String,
    swift: String,
    ty: String,
    optional: bool,
    doc: Option<String>,
}

struct Generator {
    schemas: BTreeMap<String, Value>,
    enums: BTreeMap<String, (Vec<String>, Option<String>)>,
    inline: BTreeMap<String, Vec<String>>,
    named: BTreeSet<(String, String, String)>,
}

impl Generator {
    fn new() -> Self {
        let mut schemas: BTreeMap<String, Value> =
            FILES.iter().map(|(name, file)| (name.to_string(), read_json(&format!("schema/v1/{file}")))).collect();
        schemas.insert("registry".into(), read_json("schema/v1/registry.json"));
        Generator { schemas, enums: BTreeMap::new(), inline: BTreeMap::new(), named: BTreeSet::new() }
    }

    fn resolve(&self, reference: &str, here: &str) -> Owner {
        let (file, pointer) = reference.split_once('#').unwrap_or((reference, ""));
        let name = if file.is_empty() {
            here.to_string()
        } else {
            FILES.iter().find(|(_, f)| *f == file).unwrap_or_else(|| panic!("unknown schema {file}")).0.to_string()
        };
        let definition = match pointer {
            "" => String::new(),
            p => p.strip_prefix("/$defs/").unwrap_or_else(|| panic!("unsupported $ref {reference} in {here}")).into(),
        };
        (name, definition)
    }

    fn node(&self, (file, definition): &Owner) -> &Value {
        let schema = &self.schemas[file];
        if definition.is_empty() { schema } else { &schema["$defs"][definition] }
    }

    /// Each property with the definition declaring it and whether it is required. A kind built on the header gets
    /// the header's fields, typed as the header types them, minus those it rules out.
    fn properties(&self, owner: &Owner, node: &Value) -> Vec<(String, Value, Owner, bool)> {
        let refs: Vec<Owner> = node["allOf"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["$ref"].as_str())
            .map(|r| self.resolve(r, &owner.0))
            .collect();
        let has = |d: &str| refs.contains(&("records".into(), d.into()));
        let header = has("header") && !has("no_header");
        let excluded: BTreeSet<&str> =
            node["not"]["anyOf"].as_array().into_iter().flatten().flat_map(|p| strs(&p["required"])).collect();
        let required = strs(&node["required"]);
        let mut out: Vec<(String, Value, Owner)> = vec![];
        if header {
            let owner: Owner = ("records".into(), "header".into());
            for (name, prop) in self.node(&owner)["properties"].as_object().unwrap() {
                out.push((name.clone(), prop.clone(), owner.clone()));
            }
        }
        for (name, prop) in node["properties"].as_object().into_iter().flatten() {
            if *prop == Value::Bool(false) {
                out.retain(|(n, ..)| n != name);
            } else if !(header && out.iter().any(|(n, ..)| n == name)) {
                out.push((name.clone(), prop.clone(), owner.clone()));
            }
        }
        out.into_iter()
            .filter(|(n, ..)| !excluded.contains(n.as_str()))
            .map(|(n, p, o)| {
                let req = required.contains(&n.as_str());
                (n, p, o, req)
            })
            .collect()
    }

    fn inline_name(&mut self, owner: &Owner, name: &str, what: &str) -> String {
        let key = (owner.0.clone(), owner.1.clone(), name.to_string());
        let found = INLINE.iter().find(|(f, d, p, _)| (*f, *d, *p) == (&key.0[..], &key.1[..], &key.2[..]));
        let swift = found.unwrap_or_else(|| panic!("name the inline {what} {key:?} in INLINE")).3.to_string();
        self.named.insert(key);
        swift
    }

    /// The Swift type for one property schema, and whether it may be null.
    fn swift_type(&mut self, prop: &Value, owner: &Owner, name: &str) -> (String, bool) {
        if *prop == Value::Bool(true) {
            return ("JSONValue".into(), false);
        }
        if let Some(reference) = prop["$ref"].as_str() {
            let (file, definition) = self.resolve(reference, &owner.0);
            let swift = REF_TYPES
                .iter()
                .find(|(f, d, _)| (*f, *d) == (&file[..], &definition[..]))
                .map(|t| t.2)
                .or_else(|| TYPES.iter().find(|(f, d, _)| (*f, *d) == (&file[..], &definition[..])).map(|t| t.2))
                .unwrap_or_else(|| panic!("no Swift type for {file}#{definition}"));
            return (swift.into(), false);
        }
        if let Some(c) = prop.get("const") {
            let ty = if c.is_boolean() {
                "Bool"
            } else if c.is_i64() || c.is_u64() {
                "Int"
            } else {
                "String"
            };
            return (ty.into(), false);
        }
        if let Some(values) = prop.get("enum") {
            let swift = self.inline_name(owner, name, "enum");
            let values = strs(values).into_iter().map(String::from).collect();
            self.enums.insert(swift.clone(), (values, prop["description"].as_str().map(String::from)));
            return (swift, false);
        }
        match &prop["type"] {
            Value::Array(types) => {
                let nullable = types.iter().any(|t| t == "null");
                let mut rest: Vec<&str> = types.iter().filter_map(Value::as_str).filter(|t| *t != "null").collect();
                rest.sort();
                if rest.len() == 1 {
                    let mut one = prop.clone();
                    one["type"] = json!(rest[0]);
                    return (self.swift_type(&one, owner, name).0, nullable);
                }
                if rest.iter().all(|t| ["number", "string", "boolean"].contains(t)) {
                    return ("Scalar".into(), nullable);
                }
                panic!("unsupported type list {types:?} for {owner:?} {name}");
            }
            Value::String(t) => match t.as_str() {
                "string" => return ("String".into(), false),
                "integer" => return ("Int".into(), false),
                "number" => return ("Double".into(), false),
                "boolean" => return ("Bool".into(), false),
                "array" => {
                    let ty = match prop.get("items") {
                        Some(items) => format!("[{}]", self.swift_type(items, owner, name).0),
                        None => "[JSONValue]".into(),
                    };
                    return (ty, false);
                }
                "object" => {
                    if let Some(extra) = prop.get("additionalProperties").filter(|e| e.is_object()) {
                        let inner = if extra.get("properties").is_some() {
                            self.inline_struct(extra, owner, name)
                        } else {
                            self.swift_type(extra, owner, name).0
                        };
                        return (format!("[String: {inner}]"), false);
                    }
                    if prop.get("properties").is_some() {
                        return (self.inline_struct(prop, owner, name), false);
                    }
                }
                _ => {}
            },
            _ => {}
        }
        ("JSONValue".into(), false)
    }

    fn inline_struct(&mut self, prop: &Value, owner: &Owner, name: &str) -> String {
        let swift = self.inline_name(owner, name, "object");
        if !self.inline.contains_key(&swift) {
            self.inline.insert(swift.clone(), vec![]); // reserve before recursing
            let lines = self.structure(owner, &swift, prop);
            self.inline.insert(swift.clone(), lines);
        }
        swift
    }

    fn structure(&mut self, owner: &Owner, name: &str, node: &Value) -> Vec<String> {
        let mut fields = vec![];
        let mut limits = vec![];
        for (json, prop, at, required) in self.properties(owner, node) {
            if at.0 == "sync"
                && let Some(limit) = prop.get("maxItems")
            {
                limits.push((json.clone(), limit.to_string()));
            }
            let (ty, nullable) = self.swift_type(&prop, &at, &json);
            let optional = nullable || !required;
            let doc = prop.get("description").and_then(Value::as_str).map(String::from);
            let swift = ident(camel(&json, false));
            fields.push(Field { json, swift, ty: ty + if optional { "?" } else { "" }, optional, doc });
        }
        let has_id = !NOT_IDENTIFIABLE.contains(&name) && fields.iter().any(|f| f.json == "id" && f.ty == "String");
        let conformances =
            format!("Codable, Equatable, Hashable, Sendable{}", if has_id { ", Identifiable" } else { "" });
        let mut lines = doc(node["description"].as_str(), "");
        lines.push(format!("public struct {name}: {conformances} {{"));
        for f in &fields {
            lines.extend(doc(f.doc.as_deref(), "    "));
            lines.push(format!("    public var {}: {}", f.swift, f.ty));
        }
        lines.push(String::new());
        for (json, limit) in &limits {
            lines.push(format!("    public static let max{} = {limit}", camel(json, true)));
        }
        if !limits.is_empty() {
            lines.push(String::new());
        }
        let params: Vec<String> =
            fields.iter().map(|f| format!("{}: {}{}", f.swift, f.ty, if f.optional { " = nil" } else { "" })).collect();
        lines.push(format!("    public init({}) {{", params.join(", ")));
        for f in &fields {
            lines.push(format!("        self.{} = {}", f.swift.trim_matches('`'), f.swift));
        }
        lines.extend(["    }".into(), String::new(), "    enum CodingKeys: String, CodingKey {".into()]);
        for f in &fields {
            let raw = if f.swift.trim_matches('`') != f.json { format!(" = \"{}\"", f.json) } else { String::new() };
            lines.push(format!("        case {}{raw}", f.swift));
        }
        lines.extend(["    }".into(), "}".into()]);
        lines
    }

    fn enumeration(name: &str, values: &[String], description: Option<&str>) -> Vec<String> {
        let cases: Vec<(String, &str)> = values.iter().map(|raw| (ident(camel(raw, false)), raw.as_str())).collect();
        let mut lines = doc(description, "");
        lines.push(format!("public enum {name}: Codable, CaseIterable, Hashable, Sendable {{"));
        lines.extend(cases.iter().map(|(case, _)| format!("    case {case}")));
        let all: Vec<String> = cases.iter().map(|(case, _)| format!(".{case}")).collect();
        lines.extend([
            "    /// A value from a newer byobot, kept as written so it goes back unchanged.".into(),
            "    case other(String)".into(),
            String::new(),
            format!("    public static let allCases: [{name}] = [{}]", all.join(", ")),
            String::new(),
            "    public init(rawValue: String) {".into(),
            "        switch rawValue {".into(),
        ]);
        lines.extend(cases.iter().map(|(case, raw)| format!("        case {}: self = .{case}", string(raw))));
        lines.extend([
            "        default: self = .other(rawValue)".into(),
            "        }".into(),
            "    }".into(),
            String::new(),
            "    public var rawValue: String {".into(),
            "        switch self {".into(),
        ]);
        lines.extend(cases.iter().map(|(case, raw)| format!("        case .{case}: return {}", string(raw))));
        lines.extend(
            [
                "        case .other(let value): return value",
                "        }",
                "    }",
                "",
                "    public init(from decoder: any Decoder) throws {",
                "        self.init(rawValue: try decoder.singleValueContainer().decode(String.self))",
                "    }",
                "",
                "    public func encode(to encoder: any Encoder) throws {",
                "        var container = encoder.singleValueContainer()",
                "        try container.encode(rawValue)",
                "    }",
                "}",
            ]
            .map(String::from),
        );
        lines
    }

    /// Kind versions, id namespaces, settings and the code registry from registry.json.
    fn registry(&self) -> Vec<String> {
        let reg = &self.schemas["registry"];
        let code = self.schemas["common"]["$defs"]["code"]["pattern"].as_str().unwrap();
        let obj = |v: &Value| v.as_object().cloned().unwrap_or_default();
        let quoted = |s: &str| Value::from(s).to_string();
        let mut lines: Vec<String> = [
            "/// The payload version each kind is written at.",
            "public enum KindVersion {",
            "    public static let all: [String: Int] = [",
        ]
        .map(String::from)
        .to_vec();
        for (k, v) in obj(&reg["kinds"]) {
            lines.push(format!("        {}: {},", quoted(&k), v["version"]));
        }
        lines.extend(
            ["    ]", "}", "", "/// Namespaces for ids derived from other ids (UUIDv5).", "public enum Namespace {"]
                .map(String::from),
        );
        for (k, v) in obj(&reg["namespaces"]) {
            lines.push(format!("    public static let {} = {v}", camel(&k, false)));
        }
        lines.extend(
            [
                "}",
                "",
                "/// Settings this contract knows, by record id.",
                "public enum SettingId: String, CaseIterable, Sendable {",
            ]
            .map(String::from),
        );
        for k in obj(&reg["settings"]).keys() {
            let c = camel(k, false);
            lines.push(format!("    case {c}{}", if c != *k { format!(" = \"{k}\"") } else { String::new() }));
        }
        lines.extend([
            "}".into(),
            String::new(),
            "/// The registry's codes: what each measures, its units (the first is its own) and bounds.".into(),
            "/// Anything else is your own code, prefixed `x.`.".into(),
            "public enum MetricRegistry {".into(),
            format!("    public static let codePattern = {}", string(code)),
            String::new(),
            "    public static let all: [MetricSpec] = [".into(),
        ]);
        let codes = obj(&reg["codes"]);
        for (name, spec) in &codes {
            let value = spec["value"].as_str().unwrap();
            let kind = match value {
                "quantity" => "number",
                "category" => "text",
                v => v,
            };
            let units = obj(&spec["units"]);
            let unit_list: Vec<String> = units.keys().map(|u| string(u)).collect();
            let factors: Vec<String> = units
                .iter()
                .filter(|(_, f)| !f.is_null())
                .map(|(u, f)| format!("{}: {}", string(u), number(Some(f))))
                .collect();
            let factors = if factors.is_empty() { "[:]".into() } else { format!("[{}]", factors.join(", ")) };
            let values = spec.get("values").map_or("nil".into(), |v| {
                format!("[{}]", strs(v).iter().map(|s| string(s)).collect::<Vec<_>>().join(", "))
            });
            let minimum = spec.get("minimum").or_else(|| spec.get("exclusive_minimum"));
            let on: Vec<String> = strs(&spec["on"]).iter().map(|s| string(s)).collect();
            lines.push(format!(
                "        MetricSpec(name: {}, summary: {}, units: [{}], factors: {factors}, unitRequired: {}, kind: .{kind}, \
                 minimum: {}, exclusiveMinimum: {}, maximum: {}, pattern: {}, values: {values}, on: [{}]),",
                quoted(name),
                string(spec["description"].as_str().unwrap_or("")),
                unit_list.join(", "),
                value == "quantity",
                number(minimum),
                spec.get("exclusive_minimum").is_some(),
                number(spec.get("maximum")),
                spec["pattern"].as_str().map_or("nil".into(), string),
                on.join(", "),
            ));
        }
        lines.extend([
            "    ]".into(),
            String::new(),
            "    /// The code each HealthKit type is read as.".into(),
            "    public static let healthkit: [String: String] = [".into(),
        ]);
        for (name, spec) in &codes {
            if let Some(hk) = spec["healthkit"].as_str() {
                lines.push(format!("        {}: {},", quoted(hk), quoted(name)));
            }
        }
        lines.extend(["    ]".into(), "}".into()]);
        lines
    }

    fn generate(mut self) -> String {
        let mut blocks: Vec<Vec<String>> = vec![];
        for (file, definition, name) in TYPES {
            let owner: Owner = (file.into(), definition.into());
            let node = self.node(&owner).clone();
            if let Some(values) = node.get("enum") {
                let values = strs(values).into_iter().map(String::from).collect();
                self.enums.insert(name.into(), (values, node["description"].as_str().map(String::from)));
            } else {
                blocks.push(self.structure(&owner, name, &node));
            }
        }
        let unused: Vec<_> = INLINE
            .iter()
            .filter(|(f, d, p, _)| !self.named.contains(&(f.to_string(), d.to_string(), p.to_string())))
            .collect();
        assert!(unused.is_empty(), "INLINE names nothing in the schema: {unused:?}");
        blocks.extend(std::mem::take(&mut self.inline).into_values());
        blocks.push(self.registry());
        let mut header = banner("schema/v1", "the schema");
        header.extend([
            "import Foundation".into(),
            String::new(),
            "public enum ContractVersion {".into(),
            format!(
                "    public static let schema = {}",
                self.schemas["event"]["properties"]["schema_version"]["const"]
            ),
            format!(
                "    public static let sync = {}",
                self.schemas["sync"]["$defs"]["hello"]["properties"]["protocol"]["const"]
            ),
            "}".into(),
            String::new(),
            "/// Measurements by code (`reps`, `load`, ..., or your own `x.name`).".into(),
            "public typealias Metrics = [String: Measure]".into(),
        ]);
        let enums = self.enums.iter().map(|(n, (v, d))| Self::enumeration(n, v, d.as_deref()));
        let all: Vec<String> = std::iter::once(header).chain(enums).chain(blocks).map(|b| b.join("\n")).collect();
        all.join("\n\n") + "\n"
    }
}

/// The library's activities as plan entries, one per line, so the plan sends only those it names.
fn library() -> String {
    let mut files: Vec<_> = std::fs::read_dir(root().join("library/activities"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    let entries: Vec<String> = files
        .iter()
        .map(|f| {
            let id = f.file_stem().unwrap().to_str().unwrap();
            let payload: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
            let mut entry = Map::new();
            entry.insert("id".into(), id.into());
            entry.insert("payload".into(), payload);
            entry.insert("library".into(), true.into());
            Value::Object(entry).to_string()
        })
        .collect();
    let mut lines = banner("library/activities", "the library");
    lines.extend([
        "extension ActivityLibrary {".into(),
        "    /// The activities byobot shipped with this app. The plan sends those it names, newer ones included."
            .into(),
        "    public static let bundled: [Activity] = decode(#\"\"\"".into(),
        "    [".into(),
    ]);
    let last = entries.len() - 1;
    lines.extend(entries.iter().enumerate().map(|(i, e)| format!("    {e}{}", if i < last { "," } else { "" })));
    lines.extend(["    ]".into(), "    \"\"\"#)".into(), "}".into(), String::new()]);
    lines.join("\n")
}

pub fn outputs() -> Vec<Output> {
    vec![Output::text(CONTRACT, Generator::new().generate()), Output::text(LIBRARY, library())]
}
