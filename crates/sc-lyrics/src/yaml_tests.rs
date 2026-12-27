use crate::own_text::{check, input_of, strip_word_tags};
use crate::view::OwnKind;
use crate::yaml::{looks_like_yaml, render};

const SAMPLE: &str = "version: '1.0'
metadata:
  title: Harbor Song
  duration_ms: 294000
lines:
- text: alpha beta
  start_ms: 12340
  end_ms: 13900
  words:
  - text: 'alpha '
    start_ms: 12340
  - text: beta
    start_ms: 13000
- text: gamma
  start_ms: 15000
  end_ms: 15800
- text: \"don't, stop\"
  start_ms: 16000
  end_ms: 17000
  words:
  - {text: \"don't\", start_ms: 16000}
  - {text: stop, start_ms: 16500}
plain: |-
  alpha beta
  gamma
";

#[test]
fn parses_lrclib_yaml_into_lrc_and_enhanced_lrc() {
    assert!(looks_like_yaml(SAMPLE));
    let rendered = render(SAMPLE).unwrap();
    assert_eq!(rendered.lines, 3);
    assert_eq!(
        rendered.synced_lrc,
        "[00:12.34]alpha beta\n[00:13.90]\n[00:15.00]gamma\n[00:16.00]don't, stop"
    );
    let words = rendered.synced_words.as_deref().unwrap();
    assert_eq!(
        words,
        "[00:12.34]<00:12.34>alpha <00:13.00>beta<00:13.90>\n\
         [00:13.90]\n\
         [00:15.00]gamma\n\
         [00:16.00]<00:16.00>don't, <00:16.50>stop<00:17.00>"
    );
    assert_eq!(strip_word_tags(words), rendered.synced_lrc);
}

#[test]
fn parses_indented_yaml_and_single_quote_escapes() {
    let src = "---\nversion: \"1.0\"\nlines:\n  - text: it's fine\n    start_ms: 1000\n    end_ms: 2000\n    words:\n      - text: 'it''s '\n        start_ms: 1000\n      - text: fine\n        start_ms: 1400\n...\n";
    let rendered = render(src).unwrap();
    assert_eq!(rendered.synced_lrc, "[00:01.00]it's fine");
    assert_eq!(
        rendered.synced_words.as_deref(),
        Some("[00:01.00]<00:01.00>it's <00:01.40>fine<00:02.00>")
    );
}

#[test]
fn yaml_without_words_omits_synced_words() {
    let src = "version: '1.0'\nlines:\n- {text: one, start_ms: 1000, end_ms: 2000}\n- {text: two, start_ms: 3000}\n";
    let rendered = render(src).unwrap();
    assert_eq!(
        rendered.synced_lrc,
        "[00:01.00]one\n[00:02.00]\n[00:03.00]two"
    );
    assert_eq!(rendered.synced_words, None);
}

#[test]
fn rejects_broken_yaml_anchors_and_bad_word_timings() {
    let cases = [
        "version: '2.0'\nlines:\n- {text: one, start_ms: 1000}\n",
        "version: '1.0'\nlines: []\n",
        "version: '1.0'\nlines:\n- {text: &a one, start_ms: 1000}\n",
        "version: '1.0'\nlines:\n- {text: one, start_ms: 2000}\n- {text: two, start_ms: 1000}\n",
        "version: '1.0'\nlines:\n- text: one two\n  start_ms: 1000\n  end_ms: 2000\n  words:\n  - {text: one, start_ms: 1000}\n  - {text: two, start_ms: 1000}\n",
        "version: '1.0'\nlines:\n- text: one two\n  start_ms: 1000\n  words:\n  - {text: one, start_ms: 1000}\n  - {text: three, start_ms: 1500}\n",
    ];
    for case in cases {
        assert!(render(case).is_err(), "expected error for: {case}");
    }
}

#[test]
fn paste_check_and_input_handle_yaml_and_plain_safely() {
    let verdict = check(SAMPLE);
    assert_eq!(verdict.kind, OwnKind::Synced);
    assert_eq!(verdict.lines, 3);
    assert!(verdict.can_save);
    let input = input_of(SAMPLE, &verdict);
    assert!(input.synced_lrc.is_some());
    assert!(input.synced_words.is_some());
    assert_eq!(input.plain_text, None);

    let plain_like = "Lines:\nHello world";
    assert!(!looks_like_yaml(plain_like));
    assert_eq!(check(plain_like).kind, OwnKind::Plain);
}

#[test]
fn handles_flow_apostrophes_comments_unicode_escapes_empty_end_ms_and_unknown_lists() {
    let src = "version: '1.0'
tags:
- pop
- rock
lines:
- text: don't stop # inline comment
  start_ms: 1000
  end_ms:
  words: [{text: don't, start_ms: 1000}, {text: stop, start_ms: 1400}]
- {text: Rock & Roll, start_ms: 2000, end_ms: }
- {text: \"Rock & Roll \\U0001F525\", start_ms: 3000}
- text: f**k
  start_ms: 4000
- text: \"*x*\"
  start_ms: 5000
";
    let rendered = render(src).unwrap();
    assert_eq!(rendered.lines, 5);
    assert_eq!(
        rendered.synced_lrc,
        "[00:01.00]don't stop\n[00:02.00]Rock & Roll\n[00:03.00]Rock & Roll 🔥\n[00:04.00]f**k\n[00:05.00]*x*"
    );
    assert_eq!(
        rendered.synced_words.as_deref(),
        Some(
            "[00:01.00]<00:01.00>don't <00:01.40>stop<00:01.40>\n\
             [00:02.00]Rock & Roll\n\
             [00:03.00]Rock & Roll 🔥\n\
             [00:04.00]f**k\n\
             [00:05.00]*x*"
        )
    );
}
