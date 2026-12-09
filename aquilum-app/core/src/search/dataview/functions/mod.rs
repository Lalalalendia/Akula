pub mod dates;
pub mod lists;
pub mod numbers;
pub mod periods;
pub mod text;
pub mod values;

use super::span;
use super::value::Value;

pub fn call(name: &str, arguments: Vec<Value>) -> Result<Value, String> {
    // Operations which consume their arguments keep ownership of the original
    // vector. The remaining groups borrow it and never clone for dispatch.
    match name {
        "link" => values::link(arguments),
        "default" => Ok(values::default(arguments)),
        "choice" => Ok(values::choice(arguments)),
        "object" => Ok(values::object(arguments)),
        "list" => Ok(Value::List(arguments)),
        other => call_text(other, &arguments)
            .or_else(|| call_number(other, &arguments))
            .or_else(|| call_list(other, &arguments))
            .or_else(|| call_temporal(other, &arguments))
            .ok_or_else(|| format!("Нет функции «{other}»: есть {}", available())),
    }
}

fn call_text(name: &str, arguments: &[Value]) -> Option<Value> {
    Some(match name {
        "typeof" => Value::Text(values::type_name(first(arguments)).to_owned()),
        "length" => Value::Number(text::length(first(arguments)) as f64),
        "contains" => Value::Bool(text::contains(arguments)),
        "containsword" => Value::Bool(text::contains_word(arguments)),
        "lower" => text::text_of(first(arguments), |value| value.to_lowercase()),
        "upper" => text::text_of(first(arguments), |value| value.to_uppercase()),
        "join" => text::join(arguments),
        "split" => text::split(arguments),
        "replace" => text::replace(arguments),
        "substring" => text::substring(arguments),
        "startswith" => text::ends(arguments, true),
        "endswith" => text::ends(arguments, false),
        "padleft" => text::pad(arguments, true),
        "padright" => text::pad(arguments, false),
        "truncate" => text::truncate(arguments),
        _ => return None,
    })
}

fn call_number(name: &str, arguments: &[Value]) -> Option<Value> {
    Some(match name {
        "number" => match first(arguments).as_number() {
            Some(number) => Value::Number(number),
            None => Value::Null,
        },
        "string" => Value::Text(first(arguments).text()),
        "round" => numbers::numeric(arguments, |value| value.round()),
        "floor" => numbers::numeric(arguments, f64::floor),
        "ceil" => numbers::numeric(arguments, f64::ceil),
        "trunc" => numbers::numeric(arguments, f64::trunc),
        "abs" => numbers::numeric(arguments, f64::abs),
        "sum" => Value::Number(numbers::numbers(first(arguments)).iter().sum()),
        "product" => Value::Number(numbers::numbers(first(arguments)).iter().product()),
        "average" => numbers::average(first(arguments)),
        "min" => numbers::extreme(first(arguments), true),
        "max" => numbers::extreme(first(arguments), false),
        _ => return None,
    })
}

fn call_list(name: &str, arguments: &[Value]) -> Option<Value> {
    Some(match name {
        "reverse" => lists::reverse(first(arguments)),
        "sort" => lists::sorted(first(arguments)),
        "unique" => lists::unique(first(arguments)),
        "flat" => lists::flat(first(arguments)),
        "slice" => lists::slice(arguments),
        "firstvalue" => lists::edge(first(arguments), true),
        "lastvalue" => lists::edge(first(arguments), false),
        "nonnull" => lists::nonnull(first(arguments)),
        _ => return None,
    })
}

fn call_temporal(name: &str, arguments: &[Value]) -> Option<Value> {
    Some(match name {
        "date" => dates::date(first(arguments)),
        "dur" => dates::duration_value(first(arguments)),
        "dateformat" => dates::date_format(arguments),
        "striptime" => dates::striptime(first(arguments)),
        "span" => periods::time_span(arguments),
        "bar" => periods::bar(first(arguments)),
        "percent" => periods::percent(first(arguments)),
        "remaining" => periods::remaining(first(arguments)),
        "within" => periods::within(arguments),
        "count" => periods::count(arguments),
        "previous" => span::previous(first(arguments)).unwrap_or(Value::Null),
        "delta" => periods::delta(arguments),
        _ => return None,
    })
}

pub(in crate::search::dataview) fn available() -> String {
    [
        "link", "default", "choice", "object", "typeof",
        "length", "contains", "containsword", "lower", "upper", "join", "split", "replace",
        "substring", "startswith", "endswith", "padleft", "padright", "truncate",
        "number", "string", "round", "floor", "ceil", "trunc", "abs", "sum", "product",
        "average", "min", "max",
        "list", "reverse", "sort", "unique", "flat", "slice", "firstvalue", "lastvalue",
        "nonnull", "filter", "map", "any", "all",
        "date", "dur", "dateformat", "striptime",
        "span", "bar", "percent", "remaining", "within", "count", "previous", "delta",
    ]
    .join(", ")
}

pub fn first(arguments: &[Value]) -> &Value {
    arguments.first().unwrap_or(&Value::Null)
}

#[cfg(test)]
mod tests {
    use super::call;
    use super::super::value::{Link, Value};

    fn text(value: &str) -> Value {
        Value::Text(value.to_owned())
    }

    fn run(name: &str, arguments: Vec<Value>) -> Value {
        call(name, arguments).expect("функция посчиталась")
    }

    #[test]
    fn link_takes_a_path_and_a_label() {
        let value = run("link", vec![text("Книги/Пороки.md"), text("Пять пороков")]);
        assert_eq!(
            value,
            Value::Link(Link {
                target: "Книги/Пороки.md".to_owned(),
                display: Some("Пять пороков".to_owned()),
            })
        );
    }

    #[test]
    fn link_keeps_the_target_and_replaces_only_the_label() {
        let existing = Value::Link(Link {
            target: "Книги/Пороки.md".to_owned(),
            display: Some("старая".to_owned()),
        });
        let value = run("link", vec![existing, text("новая")]);
        assert_eq!(value.text(), "новая");
    }

    #[test]
    fn link_without_a_label_falls_back_to_the_note_name() {
        let value = run("link", vec![text("Книги/Пороки.md"), Value::Null]);
        assert_eq!(value.text(), "Пороки");
    }

    #[test]
    fn default_replaces_an_empty_value_but_keeps_a_zero() {
        assert_eq!(run("default", vec![Value::Null, text("нет")]).text(), "нет");
        assert_eq!(run("default", vec![text(""), text("нет")]).text(), "нет");
        assert_eq!(
            run("default", vec![Value::List(Vec::new()), text("нет")]).text(),
            "нет"
        );
        assert_eq!(
            run("default", vec![Value::Number(0.0), text("нет")]),
            Value::Number(0.0),
            "ноль — это значение, а не пустота"
        );
        assert_eq!(
            run("default", vec![Value::Bool(false), text("нет")]),
            Value::Bool(false)
        );
    }

    #[test]
    fn contains_looks_inside_a_list_and_inside_text() {
        let tags = Value::List(vec![text("fiction"), text("classic")]);
        assert!(run("contains", vec![tags.clone(), text("fiction")]).truthy());
        assert!(run("contains", vec![tags, text("FICTION")]).truthy());
        assert!(run("contains", vec![text("Иван Ефремов"), text("ефремов")]).truthy());
        assert!(!run("contains", vec![Value::Null, text("а")]).truthy());
    }

    #[test]
    fn length_counts_items_of_a_list_and_characters_of_text() {
        assert_eq!(
            run("length", vec![Value::List(vec![text("а"), text("б")])]),
            Value::Number(2.0)
        );
        assert_eq!(run("length", vec![text("Пороки")]), Value::Number(6.0));
        assert_eq!(run("length", vec![Value::Null]), Value::Number(0.0));
    }

    #[test]
    fn join_uses_a_comma_unless_told_otherwise() {
        let list = Value::List(vec![text("а"), text("б")]);
        assert_eq!(run("join", vec![list.clone()]).text(), "а, б");
        assert_eq!(run("join", vec![list, text(" / ")]).text(), "а / б");
    }

    #[test]
    fn aggregates_ignore_empty_values() {
        let list = Value::List(vec![Value::Number(3.0), Value::Null, Value::Number(10.0)]);
        assert_eq!(run("sum", vec![list.clone()]), Value::Number(13.0));
        assert_eq!(run("min", vec![list.clone()]), Value::Number(3.0));
        assert_eq!(run("max", vec![list]), Value::Number(10.0));
    }

    #[test]
    fn an_unknown_function_names_the_ones_that_exist() {
        let error = call("dataviewjs", Vec::new()).expect_err("такой функции нет");
        assert!(error.contains("dataviewjs"));
        assert!(error.contains("link"));
    }

    #[test]
    fn every_eager_function_name_has_a_dispatch_route() {
        // filter/map/any/all are expression-level operations, not eager calls.
        let available = super::available();
        let eager: Vec<_> = available.split(", ")
            .filter(|name| !matches!(*name, "filter" | "map" | "any" | "all"))
            .collect();
        assert_eq!(eager.len(), 52);
        for name in eager {
            let result = call(name, Vec::new());
            if name == "link" {
                assert_eq!(result.unwrap_err(), "«link» ждёт хотя бы путь или ссылку");
            } else {
                assert!(result.is_ok(), "{name}: {result:?}");
            }
        }
        let error = call("LINK", Vec::new()).unwrap_err();
        assert_eq!(error, format!("Нет функции «LINK»: есть {available}"));
    }

    #[test]
    fn dispatch_preserves_owned_and_borrowed_values_across_groups() {
        let list = Value::List(vec![text("б"), text("а")]);
        assert_eq!(run("list", vec![text("б"), text("а")]), list);
        assert_eq!(run("reverse", vec![list]), Value::List(vec![text("а"), text("б")]));
        assert_eq!(run("typeof", vec![Value::Number(0.0)]), text("number"));
        assert_eq!(run("upper", vec![text("книга")]), text("КНИГА"));
        assert_eq!(run("round", vec![Value::Number(2.6)]), Value::Number(3.0));
        assert_eq!(run("span", vec![Value::Null, Value::Null]), Value::Null);
        assert_eq!(run("count", vec![Value::List(vec![Value::Null, text("а")])]), Value::Number(1.0));
    }
}
