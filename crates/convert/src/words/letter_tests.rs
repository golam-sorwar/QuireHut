use super::*;

fn make(rows: usize) -> Vec<u8> {
    let mut list = String::from("Name,Code,Extra\n");
    for i in 1..=rows {
        list.push_str(&format!("Jane {i},{i:05},\n"));
    }
    list.into_bytes()
}
fn template() -> Review {
    let mut doc = read(None).unwrap();
    doc.blocks[0].text = "Dear {{Name}}, your code is {{Code}}.".into();
    doc.blocks.push(Block {
        text: "Optional {{Extra}}".into(),
        ..Default::default()
    });
    doc
}
fn choices(data: &[u8]) -> letters::Options {
    letters::Options {
        sheet: None,
        list_revision: identify(Some(data)),
        layout: "combined".into(),
        format: "docx".into(),
        field: Some("Name".into()),
        omit: true,
    }
}
#[test]
fn gives_each_letter_the_right_name_and_zero_padded_code() {
    let data = make(200);
    let opts = choices(&data);
    let plan = letters::prepare(&data, "students.csv", &opts, &template()).unwrap();
    assert_eq!(plan.len(), 200);
    assert_eq!(plan[199].missing, vec!["Extra"]);
    let (docx, _) = letters::produce(&opts, &plan).unwrap();
    let result = read(Some(&docx)).unwrap();
    assert_eq!(result.blocks.len(), 200);
    for (i, p) in result.blocks.iter().enumerate() {
        let n = i + 1;
        assert_eq!(p.text, format!("Dear Jane {n}, your code is {n:05}."));
    }
    let parts = unpack(&docx).unwrap();
    assert_eq!(xml(&parts, MAIN).unwrap().matches("<w:pageBreakBefore/>").count(), 199);
}
#[test]
fn missing_values_and_file_names_are_checked_before_writing() {
    let data = b"Name,Code,Extra\n../../A,001,A\n../../A,002,B\n";
    let mut opts = choices(data);
    opts.layout = "separate".into();
    let plan = letters::prepare(data, "list.csv", &opts, &template()).unwrap();
    assert_ne!(plan[0].name, plan[1].name);
    assert!(!plan[0].name.contains('/'));
    let (bytes, _) = letters::produce(&opts, &plan).unwrap();
    let zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    assert_eq!(zip.len(), 2);
    assert!(zip.index_for_name(&plan[0].name).is_some());
    assert!(letters::prepare(&make(3), "list.csv", &opts, &template()).is_err());
    let mut typo = template();
    typo.blocks[0].text = "Hello {{Nme}}".into();
    assert!(letters::prepare(data, "list.csv", &opts, &typo).is_err());
}
#[test]
fn previews_a_thousand_and_never_treats_data_as_template_markup() {
    let data = make(1000);
    let plan = letters::prepare(&data, "list.csv", &choices(&data), &template()).unwrap();
    assert_eq!(plan.len(), 1000);
    assert!(plan[999].lines[0].contains("01000"));
    let data = b"Name,Code,Extra\n{{Code}} <John>,0002,Yes\n";
    let mut opts = choices(data);
    opts.layout = "labels".into();
    let plan = letters::prepare(data, "list.csv", &opts, &template()).unwrap();
    let (bytes, _) = letters::produce(&opts, &plan).unwrap();
    let parts = unpack(&bytes).unwrap();
    let doc = xml(&parts, MAIN).unwrap();
    assert!(doc.contains("<w:tbl>") && doc.contains("{{Code}} &lt;John&gt;"));
    // Every line stands close to the next one, so a row keeps the height of its label.
    let close = r#"<w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/>"#;
    assert_eq!(doc.matches("<w:p>").count(), doc.matches(close).count());
}
