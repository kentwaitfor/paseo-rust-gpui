//! Divides the windows that the original app divided. `compare/record-layout.mjs` recorded them.

use paseo_ui::layout::{
    self, Corners, Header, Insets, Intent, Overlay, Placement, Rect, Region, ToggleOwner, TopBand,
    Viewport,
};
use serde_json::{Value, json};

fn number(value: &Value) -> f32 {
    value.as_f64().unwrap() as f32
}

fn rect(value: &Value) -> Rect {
    Rect {
        x: number(&value["x"]),
        y: number(&value["y"]),
        width: number(&value["width"]),
        height: number(&value["height"]),
    }
}

fn rects(value: &Value) -> Vec<Rect> {
    value.as_array().unwrap().iter().map(rect).collect()
}

fn viewport(value: &Value) -> Viewport {
    let insets = &value["safeArea"];
    let band = &value["topBand"];
    Viewport {
        safe_area: Insets {
            top: number(&insets["top"]),
            right: number(&insets["right"]),
            bottom: number(&insets["bottom"]),
            left: number(&insets["left"]),
        },
        top_band: (!band.is_null()).then(|| TopBand {
            covered_at_end: band["trailingObstruction"]["width"].as_f64().unwrap_or(0.) as f32,
        }),
        divisions: rects(&value["divisions"]),
        has_bar_at_end: value["verticalBarEdge"] == "trailing",
        occlusions: rects(&value["occlusions"]),
        font_scale: number(&value["fontScale"]),
        ..Viewport::new(number(&value["width"]), number(&value["height"]))
    }
}

fn intent(value: &Value) -> Intent {
    let is = |key: &str| value[key].as_bool().unwrap();
    Intent {
        has_sidebars: is("chromeEnabled"),
        focus: is("focusMode"),
        sidebar_open: is("leadingWantedDocked"),
        sidebar_width: number(&value["leadingPreferredWidth"]),
        explorer_open: is("trailingWantedOpen"),
        explorer_width: number(&value["trailingPreferredWidth"]),
        explorer_min_width: number(&value["trailingMinWidth"]),
        center_min_width: number(&value["centerMinWidth"]),
        overlay: match value["activeOverlay"].as_str().unwrap() {
            "leading" => Overlay::Sidebar,
            "trailing" => Overlay::Explorer,
            _ => Overlay::None,
        },
        floats_header: is("floatingHeaderEligible"),
        window_buttons_at_left: is("hasTopLeftWindowControls"),
        sidebar_not_yet_shown: !is("leadingMounted"),
        touch: is("touchPrimaryPointer"),
        window_keeps_clear_of_top: is("consumesWideTopInset"),
    }
}

/// In the original's words.
fn told(layout: &layout::Layout, has_sidebars: bool) -> Value {
    let region = |region: &Region, visible: bool| {
        let Insets {
            top,
            right,
            bottom,
            left,
        } = region.insets;
        json!({
            "placement": match region.placement {
                Placement::Docked => "dock",
                Placement::Over => "overlay",
                Placement::Hidden => "hidden",
            },
            "visible": visible,
            "interactive": visible,
            "width": region.width,
            "height": region.height,
            "insets": { "top": top, "right": right, "bottom": bottom, "left": left },
        })
    };
    let with = |mut region: Value, more: Value| {
        region
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        region
    };
    let corners = |Corners { left, right }| match (left, right) {
        (true, true) => "both",
        (true, false) => "top-left",
        (false, true) => "top-right",
        (false, false) => "none",
    };
    let (sidebar, center, explorer) = (&layout.sidebar, &layout.center, &layout.explorer);
    assert!(has_sidebars || sidebar.region.placement == Placement::Hidden);
    json!({
        "canDockSidebars": !layout.compact,
        "division": layout.spine.map(|spine| json!({
            "sidebarWidth": spine.sidebar, "gap": spine.gap, "contentWidth": spine.content,
        })),
        "effectiveOverlay": match layout.overlay {
            Overlay::None => "none",
            Overlay::Sidebar => "leading",
            Overlay::Explorer => "trailing",
        },
        "leading": with(
            region(&sidebar.region, sidebar.region.placement != Placement::Hidden),
            json!({
                "resizable": sidebar.resizable,
                "footerRowWidth": sidebar.footer_width,
                "footerControlSize": sidebar.footer_control,
            }),
        ),
        "center": with(region(&center.region, true), json!({ "chrome": {
            "width": center.region.width,
            "headerVariant": if center.header == Header::Full { "full" } else { "compact" },
            "headerHeight": center.header_height,
            "showsTabRail": center.header == Header::Full,
            "tabRailWidth": center.tabs_width,
            "floatingHeader": center.header_floats,
            "actionsPlacement": if center.actions_in_bar { "vertical-bar" } else { "header" },
        }})),
        "trailing": with(region(&explorer.region, explorer.visible), json!({
            "resizable": explorer.region.placement == Placement::Docked,
            "minWidth": explorer.min_width,
            "containerWidth": explorer.row_width,
            "tabRailWidth": explorer.tabs_width,
        })),
        "chromeCorners": {
            "leading": corners(layout.sidebar_corners),
            "center": corners(layout.center_corners),
            "trailing": corners(layout.explorer_corners),
            "sidebarToggleOwner": match layout.toggle_owner {
                ToggleOwner::Nobody => "none",
                ToggleOwner::Window => "window",
                ToggleOwner::Content => "content",
            },
        },
    })
}

/// JavaScript writes 36.0 as 36.
fn same_numbers(value: &mut Value) {
    match value {
        Value::Number(number) => *value = json!(number.as_f64()),
        Value::Array(values) => values.iter_mut().for_each(same_numbers),
        Value::Object(values) => values.values_mut().for_each(same_numbers),
        _ => {}
    }
}

#[test]
fn it_divides_every_window_as_the_original_does() {
    let windows = include_str!("original-layouts.jsonl").lines();
    let mut count = 0;
    for line in windows {
        let mut recorded: Value = serde_json::from_str(line).unwrap();
        let wanted = intent(&recorded["intent"]);
        let layout = layout::arrange(&viewport(&recorded["viewport"]), &wanted);
        let mut ours = told(&layout, wanted.has_sidebars);
        same_numbers(&mut ours);
        same_numbers(&mut recorded["layout"]);
        for (part, original) in recorded["layout"].as_object().unwrap() {
            assert_eq!(&ours[part], original, "{part} of {line}");
        }
        count += 1;
    }
    assert_eq!(count, 300);
}
