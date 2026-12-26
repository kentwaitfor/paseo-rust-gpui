//! Pictures of a part of a page.

use paseo_browser_link::{Area, CaptureId, PageAsk, PageId, PageTell, View};
use serde_json::json;

use crate::program::{Program, VIEW, serve};

const ONE: PageId = PageId(1);

/// Two squares, in a page that is higher than the view.
const PAGE: &str = "<!doctype html><body style='margin:0;height:3000px;background:#fff'>
<div style='position:absolute;left:100px;top:100px;width:100px;height:100px;background:#f00'></div>
<div style='position:absolute;left:100px;top:1100px;width:100px;height:100px;background:#00f'></div>";

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255; 4];

/// Its size, and its colors in the corner at the start and in the one at the end. The page itself reads it.
fn capture(program: &mut Program, number: u32, area: Area) -> serde_json::Value {
    let asked = CaptureId(number);
    program.of(ONE, PageAsk::Capture { id: asked, area });
    let png = program.wait_of(ONE, "the picture of a part", |tell| match tell {
        PageTell::Captured { id, png } if *id == asked => Some(png.clone()),
        _ => None,
    });
    let png = png.expect("a picture");
    let read = format!(
        "(async () => {{
            const picture = new Image();
            picture.src = 'data:image/png;base64,{png}';
            await picture.decode();
            const canvas = new OffscreenCanvas(picture.width, picture.height);
            const context = canvas.getContext('2d');
            context.drawImage(picture, 0, 0);
            const at = (x, y) => [...context.getImageData(x, y, 1, 1).data];
            const {{ width, height }} = picture;
            return [width, height, at(0, 0), at(width - 1, height - 1)];
        }})()"
    );
    program.run(ONE, &read).unwrap()
}

#[test]
fn a_part_of_the_page_becomes_a_picture() {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    program.see(ONE, "the first square", |picture| {
        picture.at(150, 150) == [255, 0, 0]
    });
    let area = Area {
        x: 90.,
        y: 90.,
        width: 60.,
        height: 40.,
    };
    let seen = capture(&mut program, 1, area);
    assert_eq!(seen, json!([60, 40, WHITE, RED]));

    // The place counts from the start of the page, also when that is out of view.
    program.run(ONE, "scrollTo(0, 1000)").unwrap();
    let square = |picture: &crate::program::Picture| picture.at(150, 150) == [0, 0, 255];
    program.see(ONE, "the second square", square);
    let below = Area { y: 1090., ..area };
    let seen = capture(&mut program, 2, below);
    assert_eq!(seen, json!([60, 40, WHITE, BLUE]));

    // It has all the points of the screen.
    let double = View { scale: 2., ..VIEW };
    program.of(ONE, PageAsk::Resize { view: double });
    program.see(ONE, "twice as many points", |picture| {
        picture.width == VIEW.width * 2 && picture.at(300, 300) == [0, 0, 255]
    });
    let seen = capture(&mut program, 3, below);
    assert_eq!(seen, json!([120, 80, WHITE, BLUE]));
}
