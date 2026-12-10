use sc_news::{NewsBlock, NewsInline, parse_markdown};

#[test]
fn markdown_parser_emits_typed_blocks_and_blocks_unsafe_links_and_html() {
    let body = "## Title\n\nHello **bold** *italic* `code` [site](https://getsoundcloud.app).\n\n- [bad](javascript:alert(1)) ![img](https://x/a.png) <b>raw</b>\n\n> Quoted\n\n---";
    let blocks = parse_markdown(body);
    assert_eq!(
        blocks[0],
        NewsBlock::Heading {
            level: 2,
            inlines: vec![NewsInline::Text {
                text: "Title".to_owned()
            }]
        }
    );
    assert_eq!(
        blocks[1],
        NewsBlock::Paragraph {
            inlines: vec![
                NewsInline::Text {
                    text: "Hello ".to_owned()
                },
                NewsInline::Bold {
                    text: "bold".to_owned()
                },
                NewsInline::Text {
                    text: " ".to_owned()
                },
                NewsInline::Italic {
                    text: "italic".to_owned()
                },
                NewsInline::Text {
                    text: " ".to_owned()
                },
                NewsInline::Code {
                    text: "code".to_owned()
                },
                NewsInline::Text {
                    text: " ".to_owned()
                },
                NewsInline::Link {
                    label: "site".to_owned(),
                    url: "https://getsoundcloud.app".to_owned()
                },
                NewsInline::Text {
                    text: ".".to_owned()
                },
            ]
        }
    );
    let NewsBlock::List { items } = &blocks[2] else {
        panic!("expected list block");
    };
    assert_eq!(items.len(), 1);
    assert!(
        items[0]
            .iter()
            .all(|inline| !matches!(inline, NewsInline::Link { .. }))
    );
    assert_eq!(
        blocks[3],
        NewsBlock::Quote {
            inlines: vec![NewsInline::Text {
                text: "Quoted".to_owned()
            }]
        }
    );
    assert_eq!(blocks[4], NewsBlock::Divider);
}
