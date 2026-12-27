use std::ops::Range;

use gpui::SharedString;
use markdown::{
    ParseOptions,
    mdast::{self, Node},
};

use crate::{
    highlighter::HighlightTheme,
    text::{
        document::ParsedDocument,
        node::{
            self, BlockNode, CodeBlock, ImageNode, InlineNode, LinkDefinition, LinkMark,
            NodeContext, Paragraph, Span, Table, TableRow, TextMark,
        },
    },
};

/// Parse Markdown into a tree of nodes.
///
/// TODO: Remove `highlight_theme` option, this should in render stage.
pub(crate) fn parse(
    source: &str,
    cx: &mut NodeContext,
    highlight_theme: &HighlightTheme,
) -> Result<ParsedDocument, SharedString> {
    markdown::to_mdast(&source, &ParseOptions::gfm())
        .map(|n| ast_to_document(source, n, cx, highlight_theme))
        .map_err(|e| e.to_string().into())
}

fn parse_table_row(table: &mut Table, node: &mdast::TableRow, cx: &mut NodeContext) {
    let mut row = TableRow::default();
    node.children.iter().for_each(|c| {
        match c {
            Node::TableCell(cell) => {
                parse_table_cell(&mut row, cell, cx);
            }
            _ => {}
        };
    });
    table.children.push(row);
}

fn parse_table_cell(row: &mut node::TableRow, node: &mdast::TableCell, cx: &mut NodeContext) {
    let table_cell = node::TableCell {
        children: parse_inline_children(&node.children, cx),
        ..Default::default()
    };
    row.children.push(table_cell);
}

/// Push a text run with its existing `marks` plus `new_mark` across the full
/// run.
///
/// If the last mark already covers the full run, merge into it. Otherwise add a
/// new full-run mark. Empty runs are skipped so callers can flush freely.
fn push_merged(
    paragraph: &mut Paragraph,
    text: String,
    marks: Vec<(Range<usize>, TextMark)>,
    new_mark: TextMark,
) {
    if text.is_empty() {
        return;
    }

    let mut node = InlineNode::new(text).marks(marks);
    let len = node.text.len();
    if let Some(last) = node.marks.last_mut()
        && last.0.start == 0
        && last.0.end == len
    {
        last.1.merge(new_mark);
    } else {
        node.marks.push((0..len, new_mark));
    }
    paragraph.push(node);
}

/// Parse `children` and apply `mark` across each emitted text run.
///
/// Nested child marks are kept and shifted to match the combined text for the
/// current run, which lets nested emphasis like `**_x_**` render as both bold
/// and italic. Inline images split the run and are emitted as sibling image
/// nodes. The return value is the plain text from all children, for callers that
/// need to pass text back to their parent node.
fn merge_children_with_mark(
    paragraph: &mut Paragraph,
    children: &[mdast::Node],
    mark: TextMark,
    cx: &mut NodeContext,
) -> String {
    let mut text = String::new();
    let mut merged_text = String::new();
    let mut merged_marks = Vec::new();

    for child in children {
        let mut child_paragraph = Paragraph::default();
        let child_text = parse_paragraph(&mut child_paragraph, child, cx);
        text.push_str(&child_text);

        for node in child_paragraph.children {
            let merged_offset = merged_text.len();
            merged_text.push_str(&node.text);

            for (range, child_mark) in node.marks {
                merged_marks.push((
                    range.start + merged_offset..range.end + merged_offset,
                    child_mark,
                ));
            }

            if let Some(mut image) = node.image {
                if let Some(link_mark) = mark.link.clone() {
                    image.link = Some(link_mark);
                }

                // GPUI InteractiveText does not support inline images, so
                // flush the accumulated text run and emit the image as its
                // own sibling InlineNode.
                push_merged(
                    paragraph,
                    std::mem::take(&mut merged_text),
                    std::mem::take(&mut merged_marks),
                    mark.clone(),
                );
                paragraph.push(InlineNode::image(image));
            }
        }
    }

    push_merged(paragraph, merged_text, merged_marks, mark);
    text
}

fn parse_paragraph(paragraph: &mut Paragraph, node: &mdast::Node, cx: &mut NodeContext) -> String {
    let span = node.position().map(|pos| Span {
        start: cx.offset + pos.start.offset,
        end: cx.offset + pos.end.offset,
    });
    if let Some(span) = span {
        paragraph.set_span(span);
    }

    let mut text = String::new();

    match node {
        Node::Paragraph(val) => {
            val.children.iter().for_each(|c| {
                text.push_str(&parse_paragraph(paragraph, c, cx));
            });
        }
        Node::Text(val) => {
            text = val.value.clone();
            paragraph.push_str(&val.value)
        }
        Node::Emphasis(val) => {
            text = merge_children_with_mark(
                paragraph,
                &val.children,
                TextMark::default().italic(),
                cx,
            );
        }
        Node::Strong(val) => {
            text =
                merge_children_with_mark(paragraph, &val.children, TextMark::default().bold(), cx);
        }
        Node::Delete(val) => {
            text = merge_children_with_mark(
                paragraph,
                &val.children,
                TextMark::default().strikethrough(),
                cx,
            );
        }
        Node::InlineCode(val) => {
            text = val.value.clone();
            paragraph.push(
                InlineNode::new(&text).marks(vec![(0..text.len(), TextMark::default().code())]),
            );
        }
        Node::Link(val) => {
            let link_mark = Some(LinkMark {
                url: val.url.clone().into(),
                title: val.title.clone().map(|s| s.into()),
                ..Default::default()
            });

            text = merge_children_with_mark(
                paragraph,
                &val.children,
                TextMark {
                    link: link_mark,
                    ..Default::default()
                },
                cx,
            );
        }
        Node::Image(raw) => {
            paragraph.push_image(ImageNode {
                url: raw.url.clone().into(),
                title: raw.title.clone().map(|t| t.into()),
                alt: Some(raw.alt.clone().into()),
                ..Default::default()
            });
        }
        Node::InlineMath(raw) => {
            text = raw.value.clone();
            paragraph.push(
                InlineNode::new(&text).marks(vec![(0..text.len(), TextMark::default().code())]),
            );
        }
        Node::MdxTextExpression(raw) => {
            text = raw.value.clone();
            paragraph
                .push(InlineNode::new(&text).marks(vec![(0..text.len(), TextMark::default())]));
        }
        Node::Html(val) => match super::html::parse(&val.value, cx) {
            Ok(el) => {
                if el
                    .blocks
                    .first()
                    .map(|node| node.is_break())
                    .unwrap_or(false)
                {
                    text = "\n".to_owned();
                    paragraph.push(InlineNode::new(&text));
                } else {
                    if cfg!(debug_assertions) {
                        tracing::warn!("unsupported inline html tag: {:#?}", el);
                    }
                }
            }
            Err(err) => {
                if cfg!(debug_assertions) {
                    tracing::warn!("failed parsing html: {:#?}", err);
                }

                text.push_str(&val.value);
            }
        },
        Node::FootnoteReference(foot) => {
            let prefix = format!("[{}]", foot.identifier);
            paragraph.push(InlineNode::new(&prefix).marks(vec![(
                0..prefix.len(),
                TextMark {
                    italic: true,
                    ..Default::default()
                },
            )]));
        }
        Node::LinkReference(link) => {
            let link_mark = LinkMark {
                url: "".into(),
                title: link.label.clone().map(Into::into),
                identifier: Some(link.identifier.clone().into()),
            };

            text = merge_children_with_mark(
                paragraph,
                &link.children,
                TextMark {
                    link: Some(link_mark),
                    ..Default::default()
                },
                cx,
            );
        }
        _ => {
            if cfg!(debug_assertions) {
                tracing::warn!("unsupported inline node: {:#?}", node);
            }
        }
    }

    text
}

fn ast_to_document(
    source: &str,
    root: mdast::Node,
    cx: &mut NodeContext,
    highlight_theme: &HighlightTheme,
) -> ParsedDocument {
    let root = match root {
        Node::Root(r) => r,
        _ => panic!("expected root node"),
    };

    let blocks = ast_to_nodes(root.children, cx, highlight_theme);
    ParsedDocument {
        source: source.to_string().into(),
        blocks,
    }
}

/// Converts each block-level node in `children` into a `BlockNode`, keeping their order.
fn ast_to_nodes(
    children: Vec<mdast::Node>,
    cx: &mut NodeContext,
    highlight_theme: &HighlightTheme,
) -> Vec<BlockNode> {
    children
        .into_iter()
        .map(|c| ast_to_node(c, cx, highlight_theme))
        .collect()
}

/// Parses each inline node in `children`, in order, into one new paragraph.
///
/// `parse_paragraph` sets the paragraph's span from every positioned child, so the result
/// carries the span of its last positioned child; a caller that needs the parent's own span
/// overwrites it afterwards, as `paragraph_block` does.
fn parse_inline_children(children: &[mdast::Node], cx: &mut NodeContext) -> Paragraph {
    let mut paragraph = Paragraph::default();
    children.iter().for_each(|c| {
        parse_paragraph(&mut paragraph, c, cx);
    });
    paragraph
}

/// Builds a paragraph block from inline `children` whose span is the parent's own `position`,
/// shifted by `cx.offset`; the span is computed after the children are parsed.
fn paragraph_block(
    children: &[mdast::Node],
    position: Option<markdown::unist::Position>,
    cx: &mut NodeContext,
) -> BlockNode {
    let mut paragraph = parse_inline_children(children, cx);
    paragraph.span = new_span(position, cx);
    BlockNode::Paragraph(paragraph)
}

fn new_span(pos: Option<markdown::unist::Position>, cx: &NodeContext) -> Option<Span> {
    let pos = pos?;

    Some(Span {
        start: cx.offset + pos.start.offset,
        end: cx.offset + pos.end.offset,
    })
}

fn ast_to_node(
    value: mdast::Node,
    cx: &mut NodeContext,
    highlight_theme: &HighlightTheme,
) -> BlockNode {
    match value {
        Node::Root(_) => unreachable!("node::Root should be handled separately"),
        Node::Paragraph(val) => paragraph_block(&val.children, val.position, cx),
        Node::Blockquote(val) => {
            let children = ast_to_nodes(val.children, cx, highlight_theme);
            BlockNode::Blockquote {
                children,
                span: new_span(val.position, cx),
            }
        }
        Node::List(list) => {
            let children = ast_to_nodes(list.children, cx, highlight_theme);
            BlockNode::List {
                ordered: list.ordered,
                children,
                span: new_span(list.position, cx),
            }
        }
        Node::ListItem(val) => {
            let children = ast_to_nodes(val.children, cx, highlight_theme);
            BlockNode::ListItem {
                children,
                spread: val.spread,
                checked: val.checked,
                span: new_span(val.position, cx),
            }
        }
        Node::Break(val) => BlockNode::Break {
            html: false,
            span: new_span(val.position, cx),
        },
        Node::Code(raw) => BlockNode::CodeBlock(CodeBlock::new(
            raw.value.into(),
            raw.lang.map(|s| s.into()),
            highlight_theme,
            new_span(raw.position, cx),
        )),
        Node::Heading(val) => {
            let paragraph = parse_inline_children(&val.children, cx);

            BlockNode::Heading {
                level: val.depth,
                children: paragraph,
                span: new_span(val.position, cx),
            }
        }
        Node::Math(val) => BlockNode::CodeBlock(CodeBlock::new(
            val.value.into(),
            None,
            highlight_theme,
            new_span(val.position, cx),
        )),
        Node::Html(val) => match super::html::parse(&val.value, cx) {
            Ok(el) => BlockNode::Root {
                children: el.blocks,
                span: new_span(val.position, cx),
            },
            Err(err) => {
                if cfg!(debug_assertions) {
                    tracing::warn!("error parsing html: {:#?}", err);
                }

                BlockNode::Paragraph(Paragraph::new(val.value))
            }
        },
        Node::MdxFlowExpression(val) => BlockNode::CodeBlock(CodeBlock::new(
            val.value.into(),
            Some("mdx".into()),
            highlight_theme,
            new_span(val.position, cx),
        )),
        Node::Yaml(val) => BlockNode::CodeBlock(CodeBlock::new(
            val.value.into(),
            Some("yml".into()),
            highlight_theme,
            new_span(val.position, cx),
        )),
        Node::Toml(val) => BlockNode::CodeBlock(CodeBlock::new(
            val.value.into(),
            Some("toml".into()),
            highlight_theme,
            new_span(val.position, cx),
        )),
        Node::MdxJsxTextElement(val) => paragraph_block(&val.children, val.position, cx),
        Node::MdxJsxFlowElement(val) => paragraph_block(&val.children, val.position, cx),
        Node::ThematicBreak(val) => BlockNode::HorizontalRule {
            span: new_span(val.position, cx),
        },
        Node::Table(val) => {
            let mut table = Table::default();
            table.column_aligns = val
                .align
                .clone()
                .into_iter()
                .map(|align| align.into())
                .collect();
            val.children.iter().for_each(|c| {
                if let Node::TableRow(row) = c {
                    parse_table_row(&mut table, row, cx);
                }
            });
            table.span = new_span(val.position, cx);

            BlockNode::Table(table)
        }
        Node::FootnoteDefinition(def) => {
            let mut paragraph = Paragraph::default();
            let prefix = format!("[{}]: ", def.identifier);
            paragraph.push(InlineNode::new(&prefix).marks(vec![(
                0..prefix.len(),
                TextMark {
                    italic: true,
                    ..Default::default()
                },
            )]));

            def.children.iter().for_each(|c| {
                parse_paragraph(&mut paragraph, c, cx);
            });
            paragraph.span = new_span(def.position, cx);
            BlockNode::Paragraph(paragraph)
        }
        Node::Definition(def) => {
            let span = new_span(def.position, cx);
            cx.add_ref(
                def.identifier.clone().into(),
                LinkDefinition {
                    start: span.map_or(cx.offset, |span| span.start),
                    link: LinkMark {
                        url: def.url.clone().into(),
                        identifier: Some(def.identifier.clone().into()),
                        title: def.title.clone().map(Into::into),
                    },
                },
            );

            BlockNode::Definition {
                identifier: def.identifier.clone().into(),
                url: def.url.clone().into(),
                title: def.title.clone().map(|s| s.into()),
                span,
            }
        }
        _ => {
            if cfg!(debug_assertions) {
                tracing::warn!("unsupported node: {:#?}", value);
            }
            BlockNode::Unknown
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_nested_emphasis_merges_text_marks() {
        let mut cx = NodeContext::default();
        let document = parse(
            "This has **_bold and italic_** text.",
            &mut cx,
            &HighlightTheme::default_light(),
        )
        .unwrap();

        let BlockNode::Paragraph(paragraph) = &document.blocks[0] else {
            panic!("expected paragraph");
        };

        let bold_italic = paragraph
            .children
            .iter()
            .find(|child| child.text.as_ref() == "bold and italic")
            .expect("expected emphasized text");

        assert!(
            bold_italic
                .marks
                .iter()
                .any(|(_, mark)| mark.bold && mark.italic),
            "nested emphasis should produce a bold and italic mark"
        );
    }

    /// Renders a span as `start..end`, or `-` when the node carries none.
    fn span_text(span: Option<Span>) -> String {
        span.map_or_else(|| "-".to_string(), |s| format!("{}..{}", s.start, s.end))
    }

    /// Renders a block tree as variant names, spans and leaf markdown, so a test pins where a
    /// block landed, which source bytes it and its inline paragraph claim, and what it holds.
    fn outline(node: &BlockNode) -> String {
        let list =
            |children: &[BlockNode]| children.iter().map(outline).collect::<Vec<_>>().join(", ");
        match node {
            BlockNode::Root { children, span } => {
                format!("Root@{}[{}]", span_text(*span), list(children))
            }
            BlockNode::Blockquote { children, span } => {
                format!("Quote@{}[{}]", span_text(*span), list(children))
            }
            BlockNode::List {
                children,
                ordered,
                span,
            } => format!(
                "List(ordered={ordered})@{}[{}]",
                span_text(*span),
                list(children)
            ),
            BlockNode::ListItem {
                children,
                spread,
                checked,
                span,
            } => format!(
                "Item(spread={spread}, checked={checked:?})@{}[{}]",
                span_text(*span),
                list(children)
            ),
            BlockNode::Heading {
                level,
                children,
                span,
            } => format!(
                "H{level}@{}/{}({:?})",
                span_text(*span),
                span_text(children.span),
                node.to_markdown()
            ),
            BlockNode::Paragraph(paragraph) => {
                format!("P@{}({:?})", span_text(paragraph.span), node.to_markdown())
            }
            BlockNode::Table(table) => {
                let rows = table
                    .children
                    .iter()
                    .map(|row| {
                        row.children
                            .iter()
                            .map(|cell| {
                                format!(
                                    "{}{:?}",
                                    span_text(cell.children.span),
                                    BlockNode::Paragraph(cell.children.clone()).to_markdown()
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .collect::<Vec<_>>()
                    .join(" / ");
                format!("Table@{}[{rows}]", span_text(table.span))
            }
            other => format!("Other({other:?})"),
        }
    }

    /// Catches a change to `markdown.rs:ast_to_node` or `ast_to_document` that drops, reorders
    /// or re-nests a block, loses the `cx.offset` shift, or lets a paragraph keep the span of its
    /// last inline child instead of its own: selection and incremental re-parse in the text view
    /// would map to the wrong source bytes.
    #[test]
    fn markdown_blocks_keep_their_shape_and_spans() {
        let source = "# Title *em*\n\npara **b**\n\n> quote\n>\n> - nested\n\n1. one\n2. [x] done\n\n| H | I |\n|---|---|\n| a | *b* |\n";
        let mut cx = NodeContext {
            offset: 100,
            ..Default::default()
        };
        let document = parse(source, &mut cx, &HighlightTheme::default_light()).unwrap();

        assert_eq!(document.source.as_ref(), source);
        let actual = document
            .blocks
            .iter()
            .map(outline)
            .collect::<Vec<_>>()
            .join(" | ");
        assert_eq!(
            actual,
            r##"H1@100..112/108..112("# Title *em*") | P@114..124("para **b**") | Quote@126..146[P@128..133("quote"), List(ordered=false)@138..146[Item(spread=false, checked=None)@138..146[P@140..146("nested")]]] | List(ordered=true)@148..167[Item(spread=false, checked=None)@148..154[P@151..154("one")], Item(spread=false, checked=Some(true))@155..167[P@162..166("done")]] | Table@168..199[170..171"H" 174..175"I" / 190..191"a" 194..197"*b*"]"##
        );
    }

    /// Catches a change to `markdown.rs:ast_to_node` that stops turning an MDX JSX element into
    /// one paragraph of its inline children carrying the element's own span: MDX content would
    /// vanish or claim the wrong source bytes.
    #[test]
    fn mdx_jsx_elements_become_paragraphs_with_their_own_span() {
        let source = "<X>\nhi *a*\n</X>\n\nsome <Y>b **c**</Y>\n";
        let root = markdown::to_mdast(source, &ParseOptions::mdx()).unwrap();
        let Node::Root(root) = root else {
            panic!("expected root");
        };
        let mut cx = NodeContext::default();
        let theme = HighlightTheme::default_light();

        let flow = root.children[0].clone();
        assert!(matches!(flow, Node::MdxJsxFlowElement(_)));
        let Node::Paragraph(paragraph) = &root.children[1] else {
            panic!("expected paragraph");
        };
        let text = paragraph.children[1].clone();
        assert!(matches!(text, Node::MdxJsxTextElement(_)));

        let actual = [flow, text]
            .into_iter()
            .map(|node| outline(&ast_to_node(node, &mut cx, &theme)))
            .collect::<Vec<_>>()
            .join(" | ");
        assert_eq!(actual, r#"P@0..15("hi *a*") | P@22..36("b **c**")"#);
    }
}
