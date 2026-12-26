//! The menus of pages. The app draws them.

use std::os::raw::c_int;
use std::rc::Rc;

use cef::*;
use paseo_browser_link::{Menu, PageTell, Point, Writing, WrongWord};

use crate::page::Page;

fn owned(text: CefStringUserfree) -> Option<String> {
    Some(CefString::from(&text).to_string()).filter(|text| !text.is_empty())
}

fn menu(params: &ContextMenuParams) -> Menu {
    let word = owned(params.misspelled_word()).map(|word| {
        let mut suggestions = CefStringList::new();
        params.dictionary_suggestions(Some(&mut suggestions));
        WrongWord {
            word,
            suggestions: suggestions.into_iter().collect(),
        }
    });
    let can = |flag: sys::cef_context_menu_edit_state_flags_t| {
        params.edit_state_flags().as_ref().0 & flag.0 != 0
    };
    use sys::cef_context_menu_edit_state_flags_t as Flag;
    Menu {
        link: owned(params.link_url()),
        image: owned(params.source_url()).filter(|_| params.has_image_contents() == 1),
        word,
        selected: owned(params.selection_text()).is_some(),
        writing: (params.is_editable() == 1).then(|| Writing {
            can_cut: can(Flag::CM_EDITFLAG_CAN_CUT),
            can_copy: can(Flag::CM_EDITFLAG_CAN_COPY),
        }),
    }
}

wrap_context_menu_handler! {
    pub struct Menus {
        page: Rc<Page>,
    }

    impl ContextMenuHandler {
        fn run_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            _model: Option<&mut MenuModel>,
            callback: Option<&mut RunContextMenuCallback>,
        ) -> c_int {
            if let Some(params) = params {
                let at = Point { x: params.xcoord() as f32, y: params.ycoord() as f32 };
                self.page.tell(PageTell::Menu { at, menu: menu(params) });
            }
            // For Chromium it is closed at once. The app asks for what was chosen as it does for a key.
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }
    }
}
