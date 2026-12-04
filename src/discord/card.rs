use anyhow::{Context as _, Result, ensure};
use resvg::{tiny_skia, usvg};
use tokio::sync::Semaphore;

const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";
const MAX_CARD_SIDE: u32 = 1200;
static RENDER_SLOTS: Semaphore = Semaphore::const_new(2);

pub(super) async fn render(svg: String) -> Result<Vec<u8>> {
    let permit = RENDER_SLOTS
        .try_acquire()
        .context("card renderer is busy")?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        rasterize(&svg)
    })
    .await
    .context("card worker failed")?
}

fn rasterize(svg: &str) -> Result<Vec<u8>> {
    crate::lua::host_actions::validate_svg(svg).map_err(anyhow::Error::msg)?;
    let document = usvg::roxmltree::Document::parse_with_options(
        svg,
        usvg::roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 512,
            ..Default::default()
        },
    )?;
    let root = document.root_element();
    ensure!(
        root.has_tag_name((SVG_NAMESPACE, "svg")),
        "expected an SVG root"
    );
    for node in document.descendants() {
        ensure!(!node.is_pi(), "SVG processing instructions are prohibited");
        if !node.is_element() {
            continue;
        }
        let name = node.tag_name();
        ensure!(
            name.namespace() == Some(SVG_NAMESPACE)
                && (node == root
                    || matches!(
                        name.name(),
                        "g" | "rect"
                            | "circle"
                            | "ellipse"
                            | "line"
                            | "polyline"
                            | "polygon"
                            | "path"
                            | "defs"
                            | "linearGradient"
                            | "radialGradient"
                            | "stop"
                    )),
            "unsupported SVG element"
        );
        ensure!(
            node.ancestors().take(17).count() <= 16,
            "SVG nesting is too deep"
        );
        for attr in node.attributes() {
            ensure!(
                attr.namespace().is_none()
                    && matches!(
                        attr.name(),
                        "id" | "version"
                            | "width"
                            | "height"
                            | "viewBox"
                            | "preserveAspectRatio"
                            | "x"
                            | "y"
                            | "rx"
                            | "ry"
                            | "cx"
                            | "cy"
                            | "r"
                            | "fx"
                            | "fy"
                            | "fr"
                            | "x1"
                            | "y1"
                            | "x2"
                            | "y2"
                            | "d"
                            | "points"
                            | "transform"
                            | "fill"
                            | "fill-opacity"
                            | "fill-rule"
                            | "stroke"
                            | "stroke-opacity"
                            | "stroke-width"
                            | "stroke-linecap"
                            | "stroke-linejoin"
                            | "stroke-miterlimit"
                            | "opacity"
                            | "gradientUnits"
                            | "gradientTransform"
                            | "spreadMethod"
                            | "offset"
                            | "stop-color"
                            | "stop-opacity"
                    ),
                "unsupported SVG attribute"
            );
        }
    }

    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        max_depth: 16,
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&document, &options)?;
    let dimensions = tree.size().to_int_size();
    ensure!(
        dimensions.width() <= MAX_CARD_SIDE && dimensions.height() <= MAX_CARD_SIDE,
        "SVG dimensions exceed the card limit"
    );
    let mut pixmap = tiny_skia::Pixmap::new(dimensions.width(), dimensions.height())
        .context("cannot allocate card pixels")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    ensure!(
        pixmap.pixels().iter().any(|pixel| pixel.alpha() > 0),
        "card has no visible pixels"
    );
    Ok(pixmap.encode_png()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_are_visible_in_png() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><path fill="white" d="M4 28V4H8V14H20V4H24V28H20V18H8V28Z"/></svg>"#;
        let png = rasterize(svg).unwrap();
        let image = tiny_skia::Pixmap::decode_png(&png).unwrap();
        assert_eq!((image.width(), image.height()), (32, 32));
        assert_eq!(image.pixel(6, 8).unwrap().alpha(), 255);
        assert_eq!(image.pixel(12, 8).unwrap().alpha(), 0);
    }

    #[test]
    fn rejects_external_sources_dtd_filters_text_and_large_cards() {
        for inner in [
            r#"<image href="https://example.test/image.png"/>"#,
            "<filter/>",
            "<text>Missing glyph</text>",
            r##"<use href="#unknown"/>"##,
            "<script/>",
            r#"<rect style="fill: red"/>"#,
        ] {
            let svg =
                format!(r#"<svg xmlns="{SVG_NAMESPACE}" width="32" height="32">{inner}</svg>"#);
            assert!(rasterize(&svg).is_err());
        }
        let oversized = format!(r#"<svg xmlns="{SVG_NAMESPACE}" width="1201" height="100"/>"#);
        assert!(rasterize(&oversized).is_err());
        let dtd = format!(
            r#"<!DOCTYPE svg [<!ENTITY file SYSTEM "file:///example">]><svg xmlns="{SVG_NAMESPACE}"/>"#
        );
        assert!(rasterize(&dtd).is_err());
    }
}

#[cfg(test)]
mod command_tests;
