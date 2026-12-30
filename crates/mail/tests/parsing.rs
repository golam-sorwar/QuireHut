//! What the reader promises about unusual, damaged and hostile messages.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_mail::mime::{parse_mail, split_headers, ParsedMail, MAX_HEADER_BYTES, MAX_PARTS};
use ff_mail::validate::{activation_links, inspect_links, reset_links};
use std::time::{Duration, Instant};

fn one_attachment(headers: &str) -> String {
    let raw = format!(
        "Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\n{headers}\r\nContent-Transfer-Encoding: base64\r\n\r\nSGVsbG8=\r\n--b--\r\n"
    );
    let mail = parse_mail(raw.as_bytes());
    assert_eq!(mail.attachments.len(), 1, "{headers}");
    assert_eq!(mail.attachments[0].data, b"Hello", "{headers}");
    mail.attachments[0].filename.clone()
}

#[test]
fn a_part_without_headers_keeps_its_text() {
    let mail = parse_mail(
        b"Subject: Bare\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\n\r\nFirst paragraph\r\n\r\nSecond paragraph\r\n--b--\r\n",
    );
    assert_eq!(mail.text, "First paragraph\r\n\r\nSecond paragraph");
    let mail = parse_mail(b"Content-Type: multipart/mixed; boundary=b\n\n--b\n\nOne line\n--b--\n");
    assert_eq!(mail.text, "One line");
}

#[test]
fn headers_end_at_the_first_empty_line_whatever_the_line_endings() {
    for raw in ["A: 1\r\n\r\nbody", "A: 1\n\nbody", "A: 1\r\n\nbody", "A: 1\n\r\nbody"] {
        let (headers, body) = split_headers(raw.as_bytes());
        assert_eq!(headers, vec![("A".to_string(), "1".to_string())], "{raw:?}");
        assert_eq!(body, b"body", "{raw:?}");
    }
}

#[test]
fn a_dropped_header_line_does_not_add_its_continuation_to_another_header() {
    let (headers, _) = split_headers(b"Subject: Kept\r\nno colon here\r\n continued\r\n\r\n");
    assert_eq!(headers, vec![("Subject".to_string(), "Kept".to_string())]);
    let mut raw: String = (0..500).map(|n| format!("X-{n}: v\r\n")).collect();
    raw.push_str("X-Dropped: v\r\n continued\r\n\r\n");
    let (headers, _) = split_headers(raw.as_bytes());
    assert_eq!(headers.len(), 500);
    assert_eq!(headers[499].1, "v");
}

#[test]
fn headers_without_an_end_are_cut_at_the_limit_and_reported() {
    let mut raw = b"Subject: Endless\r\nX-Fill: ".to_vec();
    raw.resize(3 * MAX_HEADER_BYTES, b'x');
    let mail = parse_mail(&raw);
    let kept: usize = mail.headers.iter().map(|(k, v)| k.len() + v.len()).sum();
    assert!(kept <= MAX_HEADER_BYTES, "{kept}");
    assert_eq!(mail.subject, "Endless");
    assert!(mail.parse_warnings.iter().any(|w| w.contains("1 MiB")));
}

#[test]
fn encoded_words_that_were_split_join_without_a_gap() {
    let mail = parse_mail("Subject: =?utf-8?Q?Pay?=\r\n =?utf-8?Q?ment?= due =?utf-8?B?4oKs?=\r\n\r\n".as_bytes());
    assert_eq!(mail.subject, "Payment due €");
    // Some libraries cut a word in the middle of a character.
    let mail = parse_mail(b"Subject: =?utf-8?B?4oI=?= =?UTF-8?B?rA==?=\r\n\r\n");
    assert_eq!(mail.subject, "€");
}

#[test]
fn an_encoded_word_that_cannot_be_read_stays_as_it_was_sent() {
    let mail = parse_mail(b"Subject: Hi =?utf-8?B?%%%?= =?koi8-r?B?8NLJ18XU?=\r\n\r\n");
    assert_eq!(mail.subject, "Hi =?utf-8?B?%%%?= =?koi8-r?B?8NLJ18XU?=");
}

#[test]
fn names_with_commas_do_not_split_an_address() {
    for from in [
        "\"Doe, Jane\" <jane@example.test>",
        "=?utf-8?Q?Doe=2C_Jane?= <jane@example.test>",
    ] {
        let mail = parse_mail(format!("From: {from}\r\nTo: {from}, b@example.test\r\n\r\n").as_bytes());
        assert_eq!(mail.from_name, "Doe, Jane");
        assert_eq!(mail.from_address, "jane@example.test");
        assert_eq!(mail.to, ["jane@example.test", "b@example.test"]);
    }
}

#[test]
fn groups_comments_and_escaped_quotes_in_addresses_are_read() {
    let mail = parse_mail(
        b"From: \"Jane \\\"JJ\\\" Doe\" <jane@example.test>, Bob <bob@example.test>\r\nTo: Team: a@example.test, B <b@example.test>;\r\nCc: undisclosed-recipients:;\r\nReply-To: help@example.test (Desk, first floor)\r\n\r\n",
    );
    assert_eq!(mail.from_name, "Jane \"JJ\" Doe");
    assert_eq!(mail.from_address, "jane@example.test");
    assert_eq!(mail.to, ["a@example.test", "b@example.test"]);
    assert!(mail.cc.is_empty(), "{:?}", mail.cc);
    assert_eq!(mail.reply_to, ["help@example.test"]);
    // A quote that never closes must not hide the other addresses.
    let mail = parse_mail(b"To: \"Jane <jane@example.test>, b@example.test\r\n\r\n");
    assert_eq!(mail.to, ["jane@example.test", "b@example.test"]);
}

#[test]
fn decoded_names_never_hold_line_breaks_or_control_characters() {
    let mail =
        parse_mail(b"From: =?utf-8?Q?A=0D=0ABcc:_x=00?= <a@example.test>\r\nSubject: =?utf-8?Q?One=0ATwo=1B?=\r\n\r\n");
    assert!(!mail.from_name.chars().any(char::is_control), "{:?}", mail.from_name);
    assert!(!mail.subject.chars().any(char::is_control), "{:?}", mail.subject);
}

#[test]
fn attachment_names_are_read_in_every_common_form() {
    for (headers, name) in [
        ("Content-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"a;b=c.pdf\"", "a;b=c.pdf"),
        ("Content-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"a, \\\\ b.pdf\"", "a, _ b.pdf"),
        (
            "Content-Type: application/pdf\r\nContent-Disposition: attachment;\r\n filename*0*=utf-8''r%C3%A9sum;\r\n filename*1*=%C3%A9%20;\r\n filename*2=\"2026.pdf\"",
            "résumé 2026.pdf",
        ),
        (
            "Content-Type: application/pdf\r\nContent-Disposition: attachment; filename*1=\"part.pdf\"; filename*0=\"long-\"",
            "long-part.pdf",
        ),
        ("Content-Type: application/pdf; name=\"=?utf-8?Q?r=C3=A9?=\r\n =?utf-8?Q?sum=C3=A9.pdf?=\"", "résumé.pdf"),
    ] {
        assert_eq!(one_attachment(headers), name);
    }
}

#[test]
fn attachment_names_cannot_leave_a_folder_or_disguise_themselves() {
    for sent in [
        "../../etc/passwd",
        "..\\..\\Windows\\evil.exe",
        "/etc/cron.d/job",
        "C:\\Users\\a\\b.txt",
        "file.txt:stream",
        "a%00b.txt",
        "=?utf-8?Q?=2E=2E=2Fup=0D=0A.txt?=",
        "invoice\u{202E}fdp.exe",
    ] {
        let name = one_attachment(&format!(
            "Content-Type: application/x\r\nContent-Disposition: attachment; filename=\"{sent}\""
        ));
        assert!(!name.contains(['/', '\\', ':', '\u{202E}']), "{sent:?} gave {name:?}");
        assert!(!name.chars().any(char::is_control), "{sent:?} gave {name:?}");
        let path = std::path::Path::new(&name);
        assert_eq!(path.components().count(), 1, "{name:?}");
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some(name.as_str()));
    }
    for sent in ["..", ".", "...", " . ", ""] {
        let name = one_attachment(&format!(
            "Content-Type: application/x\r\nContent-Disposition: attachment; filename=\"{sent}\""
        ));
        assert_eq!(name, "attachment", "{sent:?}");
    }
    for sent in ["CON", "nul.txt", "Com1.pdf", "lpt9"] {
        let name = one_attachment(&format!(
            "Content-Type: application/x\r\nContent-Disposition: attachment; filename=\"{sent}\""
        ));
        assert_eq!(name, format!("_{sent}"));
    }
    let encoded = one_attachment(
        "Content-Type: application/x\r\nContent-Disposition: attachment; filename*=utf-8''..%2F..%2Fup%00.txt",
    );
    assert_eq!(encoded, ".._.._up_.txt");
    let long = one_attachment(&format!(
        "Content-Type: application/x\r\nContent-Disposition: attachment; filename=\"{}.pdf\"",
        "é".repeat(4000)
    ));
    assert!(long.len() <= 255 && long.ends_with(".pdf"), "{}", long.len());
    // A name made from the Content-ID or the type follows the same rule.
    let from_id = one_attachment("Content-Type: image/x-..\\y\r\nContent-ID: <../../up/x>");
    assert!(!from_id.contains(['/', '\\']), "{from_id}");
    // Ordinary names stay as they are.
    for sent in ["receipt.pdf", ".env", "Договор 1.2.docx", "it's (2).tar.gz"] {
        let name = one_attachment(&format!(
            "Content-Type: application/x\r\nContent-Disposition: attachment; filename=\"{sent}\""
        ));
        assert_eq!(name, sent);
    }
}

#[test]
fn a_part_of_an_unusual_type_is_listed_instead_of_lost() {
    let mail = parse_mail(
        b"Content-Type: multipart/alternative; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHi\r\n--b\r\nContent-Type: text/calendar; method=REQUEST\r\n\r\nBEGIN:VCALENDAR\r\n--b\r\nContent-Type: message/delivery-status\r\n\r\nStatus: 5.1.1\r\n--b--\r\n",
    );
    assert_eq!(mail.text, "Hi");
    let kinds: Vec<_> = mail.attachments.iter().map(|a| a.content_type.as_str()).collect();
    assert_eq!(kinds, ["text/calendar", "message/delivery-status"]);
    // An old type without a subtype means plain text.
    let mail = parse_mail(b"Content-Type: text\r\n\r\nOld style");
    assert_eq!(mail.text, "Old style");
}

#[test]
fn a_second_html_part_is_reported() {
    let mail = parse_mail(
        b"Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/html\r\n\r\n<p>One</p>\r\n--b\r\nContent-Type: text/html\r\n\r\n<p>Two</p>\r\n--b--\r\n",
    );
    assert_eq!(mail.html, "<p>One</p>");
    assert!(
        mail.parse_warnings.iter().any(|w| w.contains("HTML")),
        "{:?}",
        mail.parse_warnings
    );
}

#[test]
fn boundary_lines_allow_trailing_blanks_but_no_other_text() {
    let mail = parse_mail(
        b"Content-Type: multipart/mixed; boundary=b\r\n\r\n--b \t\r\n\r\nOne\r\n--b not a boundary\r\n--b--nor this\r\n--b--\t \r\n",
    );
    assert_eq!(mail.text, "One\r\n--b not a boundary\r\n--b--nor this");
}

#[test]
fn an_empty_boundary_is_reported_and_never_matches_a_signature() {
    let mail = parse_mail(b"Content-Type: multipart/mixed; boundary=\"\"\r\n\r\nText\r\n--\r\nJane\r\n");
    assert!(mail.parse_warnings.iter().any(|w| w.contains("boundary")), "{mail:?}");
    assert!(mail.text.is_empty());
}

#[test]
fn damaged_base64_keeps_what_can_be_read_and_says_so() {
    let read = |body: &str| {
        let raw = format!("Content-Type: application/x; name=a.bin\r\nContent-Transfer-Encoding: base64\r\n\r\n{body}");
        let mail = parse_mail(raw.as_bytes());
        (mail.attachments[0].data.clone(), !mail.parse_warnings.is_empty())
    };
    assert_eq!(read("SGVs\r\nbG8=\r\n"), (b"Hello".to_vec(), false));
    assert_eq!(read("SGVsbG8"), (b"Hello".to_vec(), false));
    // Two padded blocks after each other.
    assert_eq!(read("SGk=\r\nSGk=\r\n"), (b"HiHi".to_vec(), false));
    assert_eq!(read("SGVs*bG8="), (b"Hello".to_vec(), true));
    assert_eq!(read("SGVsbG8hQ"), (b"Hello!".to_vec(), true));
}

#[test]
fn quoted_printable_reads_raw_bytes_and_blanks_after_a_soft_break() {
    let mut raw =
        b"Content-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\ncaf"
            .to_vec();
    raw.push(0xE9);
    raw.extend_from_slice(b" one= \t\r\n two=20=\r\n");
    assert_eq!(parse_mail(&raw).text, "café one two ");
    let mail = parse_mail(b"Content-Transfer-Encoding: quoted-printable\r\n\r\n1=3D1 =ZZ end=");
    assert_eq!(mail.text, "1=1 =ZZ end");
}

#[test]
fn a_character_set_or_encoding_that_is_not_supported_is_reported() {
    let text = |charset: &str, bytes: &[u8]| {
        let mut raw = format!("Content-Type: text/plain; charset={charset}\r\n\r\n").into_bytes();
        raw.extend_from_slice(bytes);
        let mail = parse_mail(&raw);
        (mail.text, mail.parse_warnings.len())
    };
    assert_eq!(text("iso-8859-15", b"\xA4 \xBD \xE9"), ("€ œ é".into(), 0));
    assert_eq!(text("ISO-8859-1", b"\xA4"), ("¤".into(), 0));
    assert_eq!(text("us-ascii", b"plain"), ("plain".into(), 0));
    assert_eq!(text("shift_jis", b"plain"), ("plain".into(), 0));
    for other in ["shift_jis", "iso-8859-2", "latin2", "iso-8859-16", "koi8-r"] {
        assert_eq!(text(other, b"\x83\xE9").1, 1, "{other}");
    }
    assert_eq!(text("utf-16le", b"H\0i\0").1, 1);
    let mail = parse_mail(b"Content-Transfer-Encoding: x-uuencode\r\n\r\nbegin 644 a\r\n");
    assert_eq!(mail.parse_warnings.len(), 1);
}

#[test]
fn text_made_from_html_leaves_out_styles_scripts_and_comments() {
    let mail = parse_mail(
        b"Content-Type: text/html\r\n\r\n<html><head><title>T</title><style>p{color:red}</style></head><body><!--[if mso]><p>Outlook only</p><![endif]--><STYLE type=x>b{}</STYLE ><script>var code = 123456;</script><header>Top</header><p>Hello&nbsp;Jane, it&#8217;s &#x20AC;5 &amp;lt; &unknown; R&D</p></body></html>",
    );
    assert_eq!(mail.text, "Top Hello Jane, it’s €5 &lt; &unknown; R&D");
    assert_eq!(mail.preview, "Top Hello Jane, it’s €5 &lt; &unknown; R&D");
}

fn html_mail(html: &str) -> ParsedMail {
    parse_mail(format!("Content-Type: text/html; charset=utf-8\r\n\r\n{html}").as_bytes())
}

#[test]
fn text_made_from_html_leaves_out_hidden_parts_however_they_are_written() {
    for (html, text) in [
        ("<p>One</p><!-- a note --><p>Two</p>", "One\n Two"),
        ("<p>One</p><!--\r\n<p>hidden > text</p>\r\n--><p>Two</p>", "One\n Two"),
        ("A<!-- x -->B<!-- y -->C", "A B C"),
        ("A<!---->B", "A B"),
        ("A<!-->B-->C", "A C"),
        ("<p>One</p><script>var a = \"<p>no</p>\";</script><p>Two</p>", "One\n Two"),
        ("<SCRIPT type=\"text/javascript\" src=x>alert(1)</Script\n ><p>Two</p>", "Two"),
        ("<style media=\"all\">p{color:red}</style>Text", "Text"),
        ("<STYLE>b{}</STYLE >Text", "Text"),
        (
            "<html><head><meta charset=utf-8><title>Subject</title><style>a{}</style></head><body>Body</body></html>",
            "Body",
        ),
        ("<HEAD\nlang=en><link rel=x></HEAD\t>Body", "Body"),
        ("<title>Hidden</title>Shown", "Shown"),
        ("<TiTlE lang=en>x</tItLe   >Y", "Y"),
        // A longer name is another element, and its text is shown.
        (
            "<header>Top</header><heading>x</heading><styled>y</styled><titles>z</titles><scripts>w</scripts>",
            "Top x y z w",
        ),
        ("<script\u{e9}>x</script\u{e9}>y", "x y"),
        // The part that opens first decides where the hidden text ends.
        ("<script>a<!-- b -->c</script>D", "D"),
        ("<!-- <script>a</script> -->E", "E"),
        ("<style>a</style>b</style>c", "b c"),
        ("<script>var s = \"</script>\";</script>After", "\"; After"),
        ("<script/>x</script>y", "y"),
        ("<script>a</script foo>b</script>c", "c"),
        ("<p>Gr\u{fc}\u{df}e</p><style>\u{e9}{}</style><p>\u{20ac}5</p>", "Gr\u{fc}\u{df}e\n \u{20ac}5"),
        (
            "<head><title>T</title></head><body><!-- a --><style>b{}</style><script>c()</script><p>Text</p><!-- d --></body>",
            "Text",
        ),
    ] {
        assert_eq!(html_mail(html).text, text, "{html:?}");
    }
}

/// A browser hides everything after such an opening. The reader shows it, so that no text of a damaged message is lost.
#[test]
fn an_opening_that_is_never_closed_hides_nothing_after_it() {
    for (html, text) in [
        ("<p>Before</p><!-- never closed <p>After</p>", "Before\n After"),
        (
            "<p>Before</p><!-- never closed, no tag after",
            "Before\n<!-- never closed, no tag after",
        ),
        (
            "<p>Before</p><script>var a = 1; <p>After</p>",
            "Before\n var a = 1; After",
        ),
        ("<p>Before</p><style>p{} <p>After</p>", "Before\n p{} After"),
        ("<head><title>T<p>After</p>", "T After"),
        ("<p>Before</p><script src=x", "Before\n<script src=x"),
        ("<p>Before</p><title lang=en After", "Before\n<title lang=en After"),
        // Parts that do close after it are still left out.
        ("<!-- open <p>One</p><style>p{}</style><p>Two</p>", "One\n Two"),
        ("<!-- a -->One<!-- b Two", "One<!-- b Two"),
        ("<script>a</script>One<script>b Two", "One b Two"),
        ("<style>a{}</style>One<head>Two<title>Three", "One Two Three"),
    ] {
        assert_eq!(html_mail(html).text, text, "{html:?}");
    }
}

#[test]
fn the_text_of_a_link_leaves_out_hidden_parts_too() {
    let mail = html_mail(
        "<a href=\"https://example.test/a\">Go <!-- hidden --><b>now</b><style>x{}</style></a> \
<a href=\"https://example.test/b\"><!-- open Read</a> \
<a href=\"https://example.test/c\"><script>x()</script>More</a> \
<a href=\"https://example.test/d\"><title>t Read <!-- a -->on</a>",
    );
    let texts: Vec<&str> = mail.links.iter().map(|link| link.text.as_str()).collect();
    assert_eq!(texts, ["Go now", "<!-- open Read", "More", "t Read on"]);
}

/// Each message is compared with an ordinary one of the same size, so that the speed of the machine matters
/// little. An opening that never closes must not send the search for every later part to the end of the message,
/// and a letter outside ASCII beside an opening must not cost more than any other letter.
#[test]
fn html_with_openings_that_never_close_is_read_about_as_fast_as_ordinary_html() {
    const SIZE: usize = 512 * 1024;
    const LINKS: usize = 8;
    let repeated = |unit: &str, size: usize| unit.repeat(size / unit.len());
    let message = |html: &str| format!("Content-Type: text/html; charset=utf-8\r\n\r\n{html}");
    let time = |raw: &str| {
        let started = Instant::now();
        parse_mail(raw.as_bytes());
        started.elapsed()
    };
    let mut hostile: Vec<String> = [
        "<!-- note ",
        "<!--",
        "<script>x ",
        "<style x",
        "<!-- a <style>b</style> ",
        "<!-- \u{e9} <style>b</style> ",
        "<script>a <!-- b --> ",
        "<style x <!-- b --> ",
        "<head>a <!-- b --> ",
        "<title>a <!-- b --> ",
        "<!--\u{e9}",
        "<script\u{e9} <title\u{20ac}>",
    ]
    .iter()
    .map(|unit| repeated(unit, SIZE))
    .collect();
    hostile.push(format!(
        "<a href=https://example.test/>{}</a>",
        repeated("<!-- a <style>b</style> ", SIZE)
    ));
    // Many links, each with a long text of its own.
    for unit in ["<!--\u{e9}", "<!--e"] {
        let text = repeated(unit, SIZE / LINKS);
        hostile.push(
            (0..LINKS)
                .map(|n| format!("<a href=https://example.test/{n}>{text}</a>"))
                .collect(),
        );
    }
    let ordinary = message(&repeated("<p>Hello <b>Jane</b>, your code is 123456.</p>\r\n", SIZE));
    for html in hostile {
        let raw = message(&html);
        // The best of three taken in turn, so that one busy moment does not decide.
        let (mut usual, mut took) = (Duration::MAX, Duration::MAX);
        for _ in 0..3 {
            usual = usual.min(time(&ordinary));
            took = took.min(time(&raw));
            if took <= usual * 4 {
                break;
            }
        }
        let start: String = html.chars().take(60).collect();
        assert!(
            took <= usual * 4,
            "{start:?} took {took:?}, an ordinary message {usual:?}"
        );
    }
}

#[test]
fn reset_and_activation_links_can_be_opened_as_they_are_listed() {
    let mail = parse_mail(
        b"Content-Type: multipart/alternative; boundary=b\r\n\r\n--b\r\n\r\nhttps://app.example.test/reset?user=1&token=abc\r\n--b\r\nContent-Type: text/html\r\n\r\n<a href=\"https://app.example.test/reset?user=1&amp;token=abc\">Reset</a> <a href='https://app.example.test/verify?a=1&#38;b=2'>Verify</a>\r\n--b--\r\n",
    );
    let links = inspect_links(&mail);
    assert_eq!(reset_links(&links), ["https://app.example.test/reset?user=1&token=abc"]);
    assert_eq!(activation_links(&links), ["https://app.example.test/verify?a=1&b=2"]);
    // The page looks for a link by the address that the HTML holds.
    assert_eq!(links[0].url, "https://app.example.test/reset?user=1&amp;token=abc");
}

#[test]
fn a_message_with_very_many_links_is_read_quickly_and_reported() {
    let mut raw = String::from("Content-Type: text/html\r\n\r\n");
    for n in 0..20_000 {
        raw.push_str(&format!("<a href=\"https://example.test/{n}\">Link {n}</a>\r\n"));
    }
    let started = Instant::now();
    let mail = parse_mail(raw.as_bytes());
    let took = started.elapsed();
    assert_eq!(mail.links.len(), 500);
    assert!(mail.parse_warnings.iter().any(|w| w.contains("500 links")));
    assert!(took < Duration::from_secs(10), "{took:?}");
}

#[test]
fn a_message_with_very_many_parts_stops_at_the_limit() {
    let mut raw = b"Content-Type: multipart/mixed; boundary=b\r\n\r\n".to_vec();
    for _ in 0..300_000 {
        raw.extend_from_slice(b"--b\r\n\r\nx\r\n");
    }
    let started = Instant::now();
    let mail = parse_mail(&raw);
    let took = started.elapsed();
    assert!(mail.text.matches('x').count() <= MAX_PARTS);
    assert!(mail.parse_warnings.iter().any(|w| w.contains("part count")));
    assert!(took < Duration::from_secs(10), "{took:?}");
}

/// Cuts, repeats and changes a rich message in many ways. Nothing may panic, and every name stays safe.
#[test]
fn damaged_messages_never_panic_and_never_give_an_unsafe_name() {
    let seed = format!(
        "From: \"A, B\" <a@example.test>\r\nTo: G: b@example.test, =?utf-8?B?4oKs?= <c@example.test>;\r\nSubject: =?utf-8?Q?=E2=82?= =?utf-8?Q?=AC?=\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/html; charset=windows-1252\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<a href=3D\"https://example.test/?a&amp;b\">x=80</a>&#8364;\r\n--b\r\nContent-Type: image/png\r\nContent-Disposition: inline; filename*0*=utf-8''..%2F%E2%82; filename*1*=%AC.png\r\nContent-ID: <x/../y>\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--b--\r\n",
        STANDARD.encode([137u8, 80, 78, 71, 13, 10, 26, 10])
    )
    .into_bytes();
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let pieces: [&[u8]; 12] = [
        b"\r\n",
        b"\n",
        b"\"",
        b"--b",
        b"=?",
        b"?=",
        b"%",
        b"&#",
        b"\\",
        b";",
        b"\xE2\x82",
        b"\0",
    ];
    for _ in 0..3000 {
        let mut raw = seed.clone();
        for _ in 0..1 + next(6) {
            let at = next(raw.len());
            match next(4) {
                0 => raw.truncate(at.max(1)),
                1 => raw[at] = next(256) as u8,
                2 => {
                    let piece = pieces[next(pieces.len())];
                    raw.splice(at..at, piece.iter().copied());
                }
                _ => {
                    let end = (at + next(40)).min(raw.len());
                    let copy = raw[at..end].to_vec();
                    raw.splice(at..at, copy);
                }
            }
        }
        for a in parse_mail(&raw).attachments {
            assert!(
                !a.filename.is_empty() && !a.filename.contains(['/', '\\', '\0']),
                "{:?}",
                a.filename
            );
        }
    }
}
