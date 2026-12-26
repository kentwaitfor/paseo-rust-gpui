//! Drawing diagrams with letters that are all half as wide as they are high.

use paseo_mermaid::{Font, Letters, Look, NoDiagram, Reach, draw};

struct EvenLetters;

impl Letters for EvenLetters {
    fn width(&self, text: &str, font: Font) -> f64 {
        text.chars().count() as f64 * font.size / 2.
    }

    fn reach(&self, font: Font) -> Reach {
        Reach {
            above: font.size,
            below: font.size / 4.,
        }
    }
}

const LOOK: Look = Look {
    is_dark: false,
    page_width: 600.,
    thins_dates: true,
};

fn drawn(source: &str) -> String {
    drawn_as(source, LOOK)
}

fn drawn_as(source: &str, look: Look) -> String {
    draw(source, look, EvenLetters).unwrap_or_else(|why| panic!("{why:?}\n{source}"))
}

const ALL_KINDS: &[&str] = &[
    "flowchart TD\n A[Start] --> B{Ready?}\n B -->|Yes| C[Ship]",
    "graph LR; A-->B",
    "sequenceDiagram\n Alice->>Bob: Hello\n Bob-->>Alice: Hi",
    "classDiagram\n Animal <|-- Duck\n class Duck { +swim() }",
    "stateDiagram-v2\n [*] --> Still\n Still --> [*]",
    "erDiagram\n CUSTOMER ||--o{ ORDER : places",
    "gantt\n dateFormat YYYY-MM-DD\n section Build\n Design :a, 2024-01-01, 10d",
    "pie title Pets\n \"Dogs\" : 3\n \"Cats\" : 2",
    "mindmap\n root((Port))\n  Client\n  Daemon",
    "gitGraph\n commit\n branch work\n commit\n checkout main\n merge work",
    "timeline\n title Plan\n 2024 : Start\n 2025 : End",
    "journey\n title Day\n section Work\n Code: 5: Me",
    "quadrantChart\n x-axis Low --> High\n y-axis Slow --> Fast\n A: [0.3, 0.6]",
    "requirementDiagram\n requirement one {\n id: 1\n text: fast\n risk: high\n verifymethod: test\n }",
    "xychart-beta\n x-axis [a, b]\n y-axis 0 --> 10\n bar [3, 7]",
    "sankey-beta\n\na,b,10\nb,c,5\n",
    "block-beta\n columns 2\n a b",
    "packet-beta\n0-15: \"Source\"\n16-31: \"Target\"",
    "kanban\n Todo\n  [Write]\n Done\n  [Read]",
    "architecture-beta\n group api(cloud)[API]\n service db(database)[Database] in api",
    "radar-beta\n axis a, b, c\n curve one{1, 2, 3}",
    "C4Context\n Person(a, \"User\")\n System(b, \"App\")\n Rel(a, b, \"Uses\")",
];

#[test]
fn every_kind_of_diagram_is_drawn() {
    for source in ALL_KINDS {
        for is_dark in [false, true] {
            let svg = drawn_as(source, Look { is_dark, ..LOOK });
            assert!(svg.starts_with("<svg"), "{source}\n{svg}");
            assert!(svg.contains("viewBox=\""), "{source}\n{svg}");
            assert!(!svg.contains("<foreignObject"), "{source}\n{svg}");
        }
    }
}

#[test]
fn what_is_no_diagram_says_why() {
    for source in ["", "no diagram", "flowchart TD\n A[Start"] {
        let NoDiagram(why) = draw(source, LOOK, EvenLetters).expect_err(source);
        assert!(!why.is_empty(), "{source}");
    }
}

#[test]
fn a_gantt_chart_is_as_wide_as_the_page() {
    let source = ALL_KINDS[6];
    for page_width in [400., 900.] {
        let svg = drawn_as(source, Look { page_width, ..LOOK });
        let start = svg.find("viewBox=\"").expect("a size") + "viewBox=\"".len();
        let width = svg[start..].split(' ').nth(2).expect("a width");
        assert_eq!(width.parse(), Ok(page_width));
    }
}

#[test]
fn dates_on_top_of_others_are_left_out_if_wanted() {
    let source = "gantt\n dateFormat YYYY-MM-DD\n section Build\n Design :2024-01-01, 60d";
    let look = |thins_dates| Look {
        page_width: 400.,
        thins_dates,
        ..LOOK
    };
    let dates = |svg: &str| svg.matches(">2024-").count();
    let all = drawn_as(source, look(false));
    let some = drawn_as(source, look(true));
    let lines = |svg: &str| svg.matches("class=\"tick\"").count();
    assert_eq!(lines(&all), lines(&some));
    assert_eq!(dates(&all), lines(&all));
    assert!(dates(&some) > 1, "{some}");
    assert!(dates(&some) < dates(&all), "{some}");
}

#[test]
fn italics_are_drawn_in_boxes_and_stay_marks_on_lines() {
    let svg = drawn("flowchart TD\n A[<i>one</i> two] -->|<i>line</i>| B");
    assert_eq!(svg.matches("font-style=\"italic\"").count(), 1, "{svg}");
    assert!(svg.contains("&lt;i&gt;"), "{svg}");
    let svg = drawn("sequenceDiagram\n A->>B: say <i>it</i>");
    assert!(!svg.contains("font-style=\"italic\""), "{svg}");
}

#[test]
fn nothing_of_a_source_becomes_a_program_or_a_link_to_one() {
    let svg = drawn(
        "flowchart TD\n A[\"<script>alert(1)</script>x\"] --> B\n click A \"javascript:alert(1)\"",
    );
    assert!(!svg.contains("<script"), "{svg}");
    assert!(!svg.contains("javascript:"), "{svg}");
}
