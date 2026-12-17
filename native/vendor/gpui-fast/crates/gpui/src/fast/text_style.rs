//! The window's text style stack, which remembers the styles it resolves.

use crate::{
    AbsoluteLength, Pixels, SharedString, TextAlign, TextStyle, TextStyleRefinement, Window,
};
use refineable::Refineable;
use std::{cell::RefCell, rc::Rc};

#[derive(PartialEq)]
pub(crate) struct TextFontOverride {
    sources: &'static [&'static str],
    family: Option<SharedString>,
    scale: f32,
}

impl TextFontOverride {
    fn apply(&self, style: &mut TextStyle, stack: &[TextStyleRefinement]) {
        // A resolved parent may already use the replacement and scaled size.
        // Always start from the nearest *declared* values, even when crossing
        // back from a different family, e.g. a code sample inside a dialog.
        let Some((family, fixed)) = stack.iter().rev().find_map(|s| {
            s.font_family
                .as_ref()
                .map(|name| (name, s.fixed_font == Some(true)))
        }) else {
            return;
        };
        let selected = !fixed && self.sources.contains(&family.as_ref());
        if selected && let Some(replacement) = &self.family {
            style.font_family = replacement.clone();
        }
        if self.scale != 1.0
            && let Some(size) = stack.iter().rev().find_map(|s| s.font_size)
        {
            style.font_size = match size {
                AbsoluteLength::Pixels(px) if selected => (px * self.scale).into(),
                AbsoluteLength::Rems(rem) if selected => crate::rems(rem.0 * self.scale).into(),
                size => size,
            };
        }
    }
}

impl Window {
    /// Replace or scale specific families in this window. Call before laying
    /// out the root. A scale of one with no replacement restores normal styles.
    pub fn set_text_font_override(
        &mut self,
        sources: &'static [&'static str],
        family: Option<SharedString>,
        scale: f32,
    ) {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let next = (!sources.is_empty() && (family.is_some() || scale != 1.0)).then_some(
            TextFontOverride {
                sources,
                family,
                scale,
            },
        );
        if self.text_font_override != next {
            self.text_font_override = next;
            self.text_style_stack.resolved.get_mut().fill(None);
            self.refresh();
        }
    }

    /// Use the same family and size for explicit text measurements as for
    /// styled elements. Pass the original, unscaled values.
    pub fn adjusted_text_font(&self, family: &'static str, size: Pixels) -> (SharedString, Pixels) {
        if let Some(rule) = &self.text_font_override
            && rule.sources.contains(&family)
        {
            return (
                rule.family.clone().unwrap_or_else(|| family.into()),
                size * rule.scale,
            );
        }
        (family.into(), size)
    }
}

/// The text style refinements pushed while drawing, as `Window` keeps them,
/// and the text styles they resolve to.
///
/// Every text element asks for the text style in effect where it is, which
/// refines the default style by every refinement on the stack, and gets a
/// copy of its own. Elements under the same refinements, like the cells of a
/// table, all ask for the same style, so the style resolved at each depth is
/// kept until the stack changes there, and handed out as an `Rc`.
pub(crate) struct TextStyleStack {
    refinements: Vec<TextStyleRefinement>,
    /// `resolved[i]`, when known, is the default text style refined by the
    /// first `i` refinements. It always holds one more entry than
    /// `refinements`.
    resolved: RefCell<Vec<Option<Rc<TextStyle>>>>,
}

impl Default for TextStyleStack {
    fn default() -> Self {
        Self {
            refinements: Vec::new(),
            resolved: RefCell::new(vec![None]),
        }
    }
}

impl Clone for TextStyleStack {
    fn clone(&self) -> Self {
        Self {
            refinements: self.refinements.clone(),
            resolved: self.resolved.clone(),
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.refinements.clone_from(&source.refinements);
        self.resolved
            .get_mut()
            .clone_from(&source.resolved.borrow());
    }
}

impl TextStyleStack {
    pub(crate) fn push(&mut self, refinement: TextStyleRefinement) {
        self.refinements.push(refinement);
        self.resolved.get_mut().push(None);
    }

    /// Pops the refinement pushed last, dropping it where it lies rather
    /// than handing it back: nothing wants it, and it is 200-odd bytes.
    pub(crate) fn pop(&mut self) {
        if let Some(depth) = self.refinements.len().checked_sub(1) {
            self.refinements.truncate(depth);
            self.resolved.get_mut().truncate(depth + 1);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.refinements.clear();
        self.resolved.get_mut().truncate(1);
    }

    /// The default text style refined by every refinement on the stack, as
    /// [`Window::text_style`] returns it.
    #[cfg(test)]
    pub(crate) fn resolve(&self) -> Rc<TextStyle> {
        self.resolve_with_override(None)
    }

    fn resolve_with_override(&self, font_override: Option<&TextFontOverride>) -> Rc<TextStyle> {
        let mut resolved = self.resolved.borrow_mut();
        let depth = self.refinements.len();
        if let Some(style) = &resolved[depth] {
            return style.clone();
        }
        // `Rc::make_mut` clones the known style straight into the new
        // style's allocation, where a clone refined and then wrapped would be
        // copied twice more.
        let (mut style, from) = match resolved[..depth].iter().rposition(|style| style.is_some()) {
            Some(known) => (resolved[known].clone().unwrap(), known),
            None => (Rc::new(TextStyle::default()), 0),
        };
        let refined = Rc::make_mut(&mut style);
        for refinement in &self.refinements[from..] {
            refined.refine(refinement);
        }
        if let Some(rule) = font_override {
            rule.apply(refined, &self.refinements);
        }
        resolved[depth] = Some(style.clone());
        style
    }
}

impl TextStyleStack {
    /// The `text_align` of [`Self::resolve`]'s style, without resolving the
    /// rest of it: the refinement pushed last that sets it decides it.
    pub(crate) fn text_align(&self) -> TextAlign {
        let depth = self.refinements.len();
        if let Some(style) = &self.resolved.borrow()[depth] {
            return style.text_align;
        }
        self.refinements
            .iter()
            .rev()
            .find_map(|refinement| refinement.text_align)
            // As `TextStyle::default()` has it.
            .unwrap_or_default()
    }
}

/// The text style in effect, as [`Window::text_style`] returns it, without
/// copying it.
#[inline]
pub(crate) fn text_style(window: &Window) -> Rc<TextStyle> {
    window
        .text_style_stack
        .resolve_with_override(window.text_font_override.as_ref())
}

/// What painting a text element reads of the text style in effect.
pub(crate) struct TextPaintStyle {
    pub(crate) text_align: TextAlign,
}

/// The part of the text style in effect that painting text reads. Resolving
/// the whole style for it, once for every text element painted, cost more
/// than painting a short one.
#[inline]
pub(crate) fn text_paint_style(window: &Window) -> TextPaintStyle {
    TextPaintStyle {
        text_align: window.text_style_stack.text_align(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::px;

    #[test]
    fn nested_styles_scale_once_and_respect_other_families() {
        let rule = TextFontOverride {
            sources: &["UI", "Heading"],
            family: Some("Other".into()),
            scale: 1.25,
        };
        let mut stack = TextStyleStack::default();
        stack.push(TextStyleRefinement {
            font_family: Some("UI".into()),
            font_size: Some(px(12.).into()),
            ..Default::default()
        });
        assert_eq!(
            stack.resolve_with_override(Some(&rule)).font_size,
            px(15.).into()
        );
        stack.push(TextStyleRefinement::default());
        assert_eq!(
            stack.resolve_with_override(Some(&rule)).font_size,
            px(15.).into()
        );
        stack.push(TextStyleRefinement {
            font_family: Some("UI".into()),
            fixed_font: Some(true),
            ..Default::default()
        });
        let exact = stack.resolve_with_override(Some(&rule));
        assert_eq!(exact.font_size, px(12.).into());
        assert_eq!(exact.font_family.as_ref(), "UI");
        stack.pop();
        stack.push(TextStyleRefinement {
            font_family: Some("Mono".into()),
            ..Default::default()
        });
        let code = stack.resolve_with_override(Some(&rule));
        assert_eq!(code.font_size, px(12.).into());
        assert_eq!(code.font_family.as_ref(), "Mono");
        stack.push(TextStyleRefinement {
            font_family: Some("Heading".into()),
            font_size: Some(px(16.).into()),
            ..Default::default()
        });
        let heading = stack.resolve_with_override(Some(&rule));
        assert_eq!(heading.font_size, px(20.).into());
        assert_eq!(heading.font_family.as_ref(), "Other");
        stack.pop();
        assert_eq!(
            stack.resolve_with_override(Some(&rule)).font_size,
            px(12.).into()
        );
    }
}
