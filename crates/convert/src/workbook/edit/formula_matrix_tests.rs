use super::*;

#[derive(Clone, Copy)]
enum Expect {
    Num(f64, f64),
    Text(&'static str),
    Date(&'static str),
    Err(&'static str),
    Bool(bool),
    Range(f64, f64),
}

fn num(v: f64) -> Expect {
    Expect::Num(v, 1e-8)
}
fn close(v: f64, tol: f64) -> Expect {
    Expect::Num(v, tol)
}
fn txt(s: &'static str) -> Expect {
    Expect::Text(s)
}
fn date(s: &'static str) -> Expect {
    Expect::Date(s)
}
fn err(s: &'static str) -> Expect {
    Expect::Err(s)
}
fn boolean(b: bool) -> Expect {
    Expect::Bool(b)
}

fn format_expect(e: Expect) -> String {
    match e {
        Expect::Num(v, _) => format!("{v}"),
        Expect::Text(s) | Expect::Date(s) | Expect::Err(s) => s.to_owned(),
        Expect::Bool(b) => if b { "TRUE" } else { "FALSE" }.into(),
        Expect::Range(lo, hi) => format!("[{lo}, {hi})"),
    }
}

fn format_actual(cell: &Value) -> String {
    if let Some(n) = cell["value"].as_f64() {
        format!("{n}")
    } else if let Some(s) = cell["value"].as_str() {
        s.to_owned()
    } else {
        cell["value"].to_string()
    }
}

fn matches_expect(cell: &Value, expected: Expect) -> bool {
    match expected {
        Expect::Num(want, tol) => cell["value"]
            .as_f64()
            .is_some_and(|got| (got - want).abs() <= tol * want.abs().max(1.)),
        Expect::Text(want) => cell["kind"] == "text" && cell["value"].as_str() == Some(want),
        Expect::Date(want) => cell["kind"] == "date" && cell["value"].as_str() == Some(want),
        Expect::Err(want) => cell["kind"] == "error" && cell["value"].as_str() == Some(want),
        Expect::Bool(want) => {
            let label = if want { "TRUE" } else { "FALSE" };
            cell["kind"] == "boolean" && cell["value"].as_str() == Some(label)
        }
        Expect::Range(lo, hi) => cell["value"].as_f64().is_some_and(|got| got >= lo && got < hi),
    }
}

fn build_fixture() -> Vec<u8> {
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    let sheet = format!(
        r#"<worksheet xmlns="{NS}"><sheetData>
<row r="1">
  <c r="A1" t="inlineStr"><is><t>City</t></is></c>
  <c r="B1" t="inlineStr"><is><t>Amount</t></is></c>
  <c r="C1" t="inlineStr"><is><t>Qty</t></is></c>
  <c r="D1" t="inlineStr"><is><t>Date</t></is></c>
  <c r="E1" t="inlineStr"><is><t>Flag</t></is></c>
  <c r="F1" t="inlineStr"><is><t>Code</t></is></c>
  <c r="G1" t="inlineStr"><is><t>Score</t></is></c>
  <c r="H1" t="inlineStr"><is><t>Note</t></is></c>
</row>
<row r="2">
  <c r="A2" t="inlineStr"><is><t>Cork</t></is></c>
  <c r="B2"><v>10</v></c>
  <c r="C2"><v>2</v></c>
  <c r="D2" t="d"><v>2024-01-15</v></c>
  <c r="E2" t="b"><v>1</v></c>
  <c r="F2" t="inlineStr"><is><t>a*b</t></is></c>
  <c r="G2"><v>4</v></c>
  <c r="H2" t="inlineStr"><is><t>5</t></is></c>
</row>
<row r="3">
  <c r="A3" t="inlineStr"><is><t>Dublin</t></is></c>
  <c r="B3"><v>20</v></c>
  <c r="C3"><v>3</v></c>
  <c r="D3" t="d"><v>2024-02-20</v></c>
  <c r="E3" t="b"><v>0</v></c>
  <c r="F3" t="inlineStr"><is><t>axb</t></is></c>
  <c r="G3"><v>8</v></c>
</row>
<row r="4">
  <c r="A4" t="inlineStr"><is><t>Galway</t></is></c>
  <c r="B4"><v>30</v></c>
  <c r="C4"><v>4</v></c>
  <c r="D4" t="d"><v>2024-03-10</v></c>
  <c r="E4" t="b"><v>1</v></c>
  <c r="F4" t="inlineStr"><is><t>a?b</t></is></c>
  <c r="G4"><v>8</v></c>
  <c r="H4" t="inlineStr"><is><t>hello</t></is></c>
</row>
<row r="5">
  <c r="A5" t="inlineStr"><is><t>Cork</t></is></c>
  <c r="B5"><v>40</v></c>
  <c r="C5"><v>5</v></c>
  <c r="D5" t="d"><v>2024-04-05</v></c>
  <c r="F5" t="inlineStr"><is><t>a~b</t></is></c>
  <c r="G5"><v>12</v></c>
  <c r="H5"><v>10</v></c>
</row>
<row r="6">
  <c r="A6" t="inlineStr"><is><t>Athens</t></is></c>
  <c r="B6"><v>50</v></c>
  <c r="C6"><v>1</v></c>
  <c r="D6" t="d"><v>2024-05-01</v></c>
  <c r="E6" t="b"><v>1</v></c>
  <c r="F6" t="inlineStr"><is><t>abc</t></is></c>
  <c r="G6"><v>16</v></c>
  <c r="H6" t="inlineStr"><is><t></t></is></c>
</row>
<row r="7">
  <c r="B7"><v>0</v></c>
  <c r="C7"><v>2</v></c>
  <c r="E7" t="b"><v>0</v></c>
  <c r="F7" t="inlineStr"><is><t>alpha</t></is></c>
  <c r="G7"><v>20</v></c>
  <c r="H7"><v>2</v></c>
</row>
<row r="8">
  <c r="A8" t="inlineStr"><is><t>beta</t></is></c>
  <c r="B8"><v>-100</v></c>
  <c r="C8"><v>110</v></c>
  <c r="D8"><v>1</v></c>
  <c r="E8"><v>2</v></c>
  <c r="F8"><v>3</v></c>
  <c r="G8"><v>4</v></c>
  <c r="H8"><v>5</v></c>
</row>
<row r="9">
  <c r="A9" t="e"><v>#DIV/0!</v></c>
  <c r="B9" t="e"><v>#N/A</v></c>
  <c r="C9" t="e"><v>#VALUE!</v></c>
  <c r="D9" t="e"><v>#NUM!</v></c>
</row>
<row r="10">
  <c r="A10"><v>100</v></c>
  <c r="B10"><v>50</v></c>
  <c r="C10"><v>20</v></c>
  <c r="D10"><v>5</v></c>
</row>
</sheetData></worksheet>"#
    );
    parts.push(("xl/worksheets/sheet1.xml".into(), sheet.into_bytes()));
    package(&parts).unwrap()
}

#[test]
fn formula_matrix_matches_excel_across_all_supported_functions() {
    let book = build_fixture();
    let cases: Vec<(&str, Expect)> = vec![
        // --- Math & rounding ---
        ("=ABS(-42.5)", num(42.5)),
        ("=CEILING(5,2)", num(6.)),
        ("=CEILING(-3.4,2)", num(-2.)),
        ("=FLOOR(5,2)", num(4.)),
        ("=FLOOR(-3.4,2)", num(-4.)),
        ("=EXP(0)", num(1.)),
        ("=EXP(1)", close(std::f64::consts::E, 1e-10)),
        ("=INT(3.9)", num(3.)),
        ("=INT(-3.1)", num(-4.)),
        ("=LN(EXP(2))", num(2.)),
        ("=LN(0)", err("#NUM!")),
        ("=LOG(100)", num(2.)),
        ("=LOG(8,2)", num(3.)),
        ("=LOG(-1)", err("#NUM!")),
        ("=LOG10(1000)", num(3.)),
        ("=LOG10(0.01)", num(-2.)),
        ("=LOG10(-5)", err("#NUM!")),
        ("=MOD(10,3)", num(1.)),
        ("=MOD(-9,4)", num(3.)),
        ("=MOD(5,0)", err("#DIV/0!")),
        ("=PI()", close(std::f64::consts::PI, 1e-12)),
        ("=POWER(2,10)", num(1024.)),
        ("=PRODUCT(C2:C6)", num(120.)),
        ("=ROUND(1.005,2)", num(1.01)),
        ("=ROUND(145,-1)", num(150.)),
        ("=ROUNDDOWN(3.99,1)", num(3.9)),
        ("=ROUNDDOWN(-3.99,1)", num(-3.9)),
        ("=ROUNDUP(3.01,1)", num(3.1)),
        ("=ROUNDUP(-3.01,1)", num(-3.1)),
        ("=SIGN(-7)", num(-1.)),
        ("=SIGN(0)", num(0.)),
        ("=SIGN(7)", num(1.)),
        ("=SQRT(81)", num(9.)),
        ("=SQRT(-1)", err("#NUM!")),
        ("=SUM(B2:B6)", num(150.)),
        ("=SUMSQ(3,4)", num(25.)),
        ("=SUMSQ(D8:H8)", num(55.)),
        ("=TRUNC(8.9)", num(8.)),
        ("=TRUNC(-8.9)", num(-8.)),
        ("=TRUNC(8.97,1)", num(8.9)),
        ("=TRUNC(1234,-2)", num(1200.)),
        ("=EVEN(1.5)", num(2.)),
        ("=EVEN(3)", num(4.)),
        ("=EVEN(-1)", num(-2.)),
        ("=EVEN(0)", num(0.)),
        ("=EVEN(TRUE)", err("#VALUE!")),
        ("=ODD(1.5)", num(3.)),
        ("=ODD(2)", num(3.)),
        ("=ODD(0)", num(1.)),
        ("=ODD(-1)", num(-1.)),
        ("=ODD(-2)", num(-3.)),
        ("=ODD(TRUE)", err("#VALUE!")),
        ("=GCD(24,36)", num(12.)),
        ("=GCD(0,5)", num(5.)),
        ("=GCD(0,0)", num(0.)),
        ("=GCD(-2,4)", err("#NUM!")),
        ("=GCD(TRUE,2)", err("#VALUE!")),
        ("=RAND()", Expect::Range(0., 1.)),
        ("=RANDBETWEEN(5,5)", num(5.)),
        ("=RANDBETWEEN(1,10)", Expect::Range(1., 11.)),
        // --- Coercion & operators ---
        ("=SUM(\"5\",3)", num(8.)),
        ("=\"5\"+3", num(8.)),
        ("=+\"5\"", num(5.)),
        ("=-\"5\"", num(-5.)),
        ("=\"10\"*\"2.5\"", num(25.)),
        ("=\"12.5%\"+0", num(0.125)),
        ("=TRUE+5", num(6.)),
        ("=FALSE*10", num(0.)),
        ("=SUM(TRUE,3)", num(4.)),
        ("=SUM(\"abc\",3)", err("#VALUE!")),
        ("=\"abc\"+1", err("#VALUE!")),
        ("=SUM(H2:H6)", num(10.)),
        ("=SUM(E2:E6)", num(0.)),
        ("=AVERAGE(\"5\",3)", num(4.)),
        ("=AVERAGE(H2:H6)", num(10.)),
        ("=COUNT(\"5\",3)", num(2.)),
        ("=COUNT(\"abc\",3)", num(1.)),
        ("=COUNT(TRUE,3)", num(2.)),
        ("=COUNT(H2:H6)", num(1.)),
        ("=COUNT(A9:D9)", num(0.)),
        ("=\"x\"&TRUE", txt("xTRUE")),
        ("=\"x\"&FALSE", txt("xFALSE")),
        ("=2^3", num(8.)),
        ("=0^0", err("#NUM!")),
        ("=(-2)^0.5", err("#NUM!")),
        ("=50%", num(0.5)),
        // --- Aggregates & statistics ---
        ("=AVERAGE(B2:B6)", num(30.)),
        ("=AVERAGE(A1:A1)", err("#DIV/0!")),
        ("=AVERAGEA(H2:H6)", num(2.5)),
        ("=AVERAGEA(E2:E6)", num(0.75)),
        ("=AVERAGEA(1,TRUE,\"3\")", close(5. / 3., 1e-10)),
        ("=COUNTA(A2:A7)", num(5.)),
        ("=COUNTA(A9:D9)", num(4.)),
        ("=COUNTBLANK(A2:A7)", num(1.)),
        ("=COUNTBLANK(H2:H6)", num(2.)),
        ("=CORREL(B2:B6,B2:B6)", num(1.)),
        ("=CORREL(D8:H8,D8:H8)", num(1.)),
        ("=LARGE(B2:B6,2)", num(40.)),
        ("=SMALL(B2:B6,2)", num(20.)),
        ("=MAX(B2:B6)", num(50.)),
        ("=MIN(B2:B6)", num(10.)),
        ("=MEDIAN(B2:B6)", num(30.)),
        ("=MEDIAN(2,4,6,8)", num(5.)),
        ("=MODE(G2:G6)", num(8.)),
        ("=MODE.SNGL(G2:G6)", num(8.)),
        ("=MODE(B2:B6)", err("#N/A")),
        ("=PERCENTILE(B2:B6,0.25)", num(20.)),
        ("=QUARTILE(B2:B6,3)", num(40.)),
        ("=RANK(30,B2:B6)", num(3.)),
        ("=RANK(30,B2:B6,1)", num(3.)),
        ("=STDEV(D8:H8)", close(2.5_f64.sqrt(), 1e-10)),
        ("=VAR(D8:H8)", num(2.5)),
        ("=SUBTOTAL(9,B2:B6)", num(150.)),
        ("=SUBTOTAL(2,A9:D9)", num(0.)),
        // --- Conditional (*IF / *IFS) ---
        ("=COUNTIF(A2:A6,\"Cork\")", num(2.)),
        ("=COUNTIF(A2:A6,\"cork\")", num(2.)),
        ("=COUNTIF(A2:A6,\"A*\")", num(1.)),
        ("=COUNTIF(A2:A6,\"??????\")", num(3.)),
        ("=COUNTIF(A2:A7,\"<>Cork\")", num(4.)),
        ("=COUNTIF(A2:A7,\"\")", num(1.)),
        ("=COUNTIF(A2:A7,\"<>\")", num(5.)),
        ("=COUNTIF(H2:H6,\"\")", num(2.)),
        ("=COUNTIF(H2:H6,\"<>\")", num(4.)),
        ("=COUNTIF(F2:F6,\"a~*b\")", num(1.)),
        ("=COUNTIF(F2:F6,\"a~?b\")", num(1.)),
        ("=COUNTIF(F2:F6,\"a~~b\")", num(1.)),
        ("=COUNTIF(F2:F6,\"a?b\")", num(4.)),
        ("=COUNTIF(H2:H6,5)", num(1.)),
        ("=COUNTIF(E2:E6,TRUE)", num(3.)),
        ("=COUNTIFS(A2:A6,\"Cork\",C2:C6,\">2\")", num(1.)),
        ("=SUMIF(A2:A6,\"Cork\",B2:B6)", num(50.)),
        ("=SUMIF(A2:A6,\"A*\",B2:B6)", num(50.)),
        ("=SUMIF(A2:A7,\"<>Cork\",B2:B7)", num(100.)),
        ("=SUMIF(D2:D6,\">2024-03-01\",B2:B6)", num(120.)),
        ("=SUMIF(D2:D6,\">=\"&DATE(2024,4,5),B2:B6)", num(90.)),
        ("=SUMIF(B2:B6,\">25\")", num(120.)),
        ("=SUMIFS(B2:B6,A2:A6,\"Cork\",C2:C6,\">=3\")", num(40.)),
        ("=AVERAGEIF(A2:A6,\"Cork\",B2:B6)", num(25.)),
        ("=AVERAGEIF(A2:A6,\"Missing\",B2:B6)", err("#DIV/0!")),
        ("=AVERAGEIFS(B2:B6,E2:E6,TRUE)", num(30.)),
        ("=MINIFS(B2:B6,A2:A6,\"Cork\")", num(10.)),
        ("=MAXIFS(B2:B6,A2:A6,\"Cork\")", num(40.)),
        ("=MINIFS(B2:B6,E2:E6,TRUE)", num(10.)),
        ("=MAXIFS(B2:B6,E2:E6,TRUE)", num(50.)),
        ("=SUMIF(A:A,\"Cork\",B:B)", num(50.)),
        // --- Lookups & array math ---
        ("=VLOOKUP(\"Dublin\",A2:C6,2,FALSE)", num(20.)),
        ("=VLOOKUP(\"A*\",A2:B6,2,FALSE)", num(50.)),
        ("=VLOOKUP(\"Missing\",A2:B6,2,FALSE)", err("#N/A")),
        ("=VLOOKUP(25,B2:C6,2,TRUE)", num(3.)),
        ("=VLOOKUP(25,B2:C6,2)", num(3.)),
        ("=VLOOKUP(5,B2:C6,2,1)", err("#N/A")),
        ("=VLOOKUP(10,B2:C6,5,FALSE)", err("#REF!")),
        ("=VLOOKUP(10,B2:C6,0,FALSE)", err("#VALUE!")),
        ("=HLOOKUP(3,D8:H8,1,FALSE)", num(3.)),
        ("=HLOOKUP(3.5,D8:H8,1,TRUE)", num(3.)),
        ("=HLOOKUP(\"City\",A1:C2,2,FALSE)", txt("Cork")),
        ("=MATCH(\"Galway\",A2:A6,0)", num(3.)),
        ("=MATCH(\"a*\",A2:A6,0)", num(5.)),
        ("=MATCH(25,B2:B6,1)", num(2.)),
        ("=MATCH(25,B2:B6)", num(2.)),
        ("=MATCH(3,D8:F8,0)", num(3.)),
        ("=MATCH(35,A10:D10,-1)", num(2.)),
        ("=MATCH(1,A10:D10,-1)", num(4.)),
        ("=MATCH(200,A10:D10,-1)", err("#N/A")),
        ("=MATCH(100,B2:B6,0)", err("#N/A")),
        ("=MATCH(\"Cork\",A2:A6,FALSE)", num(1.)),
        ("=LOOKUP(25,B2:B6,A2:A6)", txt("Dublin")),
        ("=LOOKUP(25,B2:C6)", num(3.)),
        ("=LOOKUP(5,B2:B6,A2:A6)", err("#N/A")),
        ("=INDEX(A2:C6,3,1)", txt("Galway")),
        ("=INDEX(B2:C6,2,2)", num(3.)),
        ("=SUM(INDEX(B2:C6,0,2))", num(15.)),
        ("=SUM(INDEX(B2:C6,3,0))", num(34.)),
        ("=AVERAGE(INDEX(B2:C6,2,0))", num(11.5)),
        ("=INDEX(B2:B6,9)", err("#REF!")),
        ("=SUMPRODUCT((A2:A6=\"Cork\")*B2:B6)", num(50.)),
        ("=SUMPRODUCT(--(A2:A6=\"Cork\"),B2:B6)", num(50.)),
        ("=SUMPRODUCT(B2:B6,C2:C6)", num(450.)),
        ("=SUMPRODUCT(A2:A6,B2:B6)", num(0.)),
        ("=XLOOKUP(\"Galway\",A2:A6,B2:B6)", num(30.)),
        ("=XMATCH(\"Galway\",A2:A6)", num(3.)),
        // --- Logic & inspection ---
        ("=AND(TRUE,1,2=2)", boolean(true)),
        ("=OR(FALSE,1=2)", boolean(false)),
        ("=NOT(TRUE)", boolean(false)),
        ("=XOR(TRUE,FALSE,TRUE)", boolean(false)),
        ("=TRUE()", boolean(true)),
        ("=FALSE()", boolean(false)),
        ("=CHOOSE(2,10,20,30)", num(20.)),
        ("=IF(B2>5,\"big\",\"small\")", txt("big")),
        ("=IFS(FALSE,1,TRUE,2,TRUE,3)", num(2.)),
        ("=IFS(FALSE,1,FALSE,2)", err("#N/A")),
        ("=IFS(TRUE,1,FALSE,1/0)", num(1.)),
        ("=SWITCH(A2,\"Cork\",1,\"Dublin\",2,3)", num(1.)),
        ("=IFERROR(1/0,99)", num(99.)),
        ("=IFERROR(#VALUE!,\"fixed\")", txt("fixed")),
        ("=IFERROR(7,99)", num(7.)),
        ("=IFNA(#N/A,99)", num(99.)),
        ("=IFNA(1/0,99)", err("#DIV/0!")),
        ("=ISBLANK(E5)", boolean(true)),
        ("=ISBLANK(B2)", boolean(false)),
        ("=ISERROR(A9)", boolean(true)),
        ("=ISERROR(B9)", boolean(true)),
        ("=ISERROR(5)", boolean(false)),
        ("=ISNA(B9)", boolean(true)),
        ("=ISNA(A9)", boolean(false)),
        ("=ISNA(5)", boolean(false)),
        ("=ISNUMBER(B2)", boolean(true)),
        ("=ISNUMBER(A2)", boolean(false)),
        ("=ISTEXT(A2)", boolean(true)),
        ("=ISTEXT(B2)", boolean(false)),
        ("=ISEVEN(4)", boolean(true)),
        ("=ISEVEN(3)", boolean(false)),
        ("=ISEVEN(2.9)", boolean(true)),
        ("=ISEVEN(TRUE)", err("#VALUE!")),
        ("=ISODD(3)", boolean(true)),
        ("=ISODD(4)", boolean(false)),
        ("=ISODD(TRUE)", err("#VALUE!")),
        // --- Text ---
        ("=CHAR(65)", txt("A")),
        ("=CHAR(128)", txt("€")),
        ("=CHAR(0)", err("#VALUE!")),
        ("=CHAR(256)", err("#VALUE!")),
        ("=CODE(\"A\")", num(65.)),
        ("=CODE(\"€\")", num(128.)),
        ("=CODE(\"\")", err("#VALUE!")),
        ("=ADDRESS(2,3)", txt("$C$2")),
        ("=ADDRESS(2,3,2)", txt("C$2")),
        ("=ADDRESS(2,3,3)", txt("$C2")),
        ("=ADDRESS(2,3,4)", txt("C2")),
        ("=ADDRESS(2,3,1,FALSE)", txt("R2C3")),
        ("=ADDRESS(2,3,1,TRUE,\"Sheet 2\")", txt("'Sheet 2'!$C$2")),
        ("=ADDRESS(2,3,1,TRUE,\"Sales\")", txt("Sales!$C$2")),
        ("=ADDRESS(0,1)", err("#VALUE!")),
        ("=CLEAN(\"a\tb\")", txt("ab")),
        ("=CONCAT(\"a\",\"b\",\"c\")", txt("abc")),
        ("=TEXTJOIN(\"-\",TRUE,A2:A4)", txt("Cork-Dublin-Galway")),
        ("=EXACT(\"Cork\",\"cork\")", boolean(false)),
        ("=FIND(\"b\",\"abc\")", num(2.)),
        ("=FIND(\"z\",\"abc\")", err("#VALUE!")),
        ("=SEARCH(\"B\",\"abc\")", num(2.)),
        ("=LEFT(\"hello\",2)", txt("he")),
        ("=RIGHT(\"hello\",2)", txt("lo")),
        ("=MID(\"abcdef\",2,3)", txt("bcd")),
        ("=LEN(\"hello\")", num(5.)),
        ("=LOWER(\"ABC\")", txt("abc")),
        ("=UPPER(\"abc\")", txt("ABC")),
        ("=PROPER(\"hello world\")", txt("Hello World")),
        ("=REPLACE(\"abcdef\",2,3,\"XY\")", txt("aXYef")),
        ("=REPT(\"x\",4)", txt("xxxx")),
        ("=SUBSTITUTE(\"a-b-c\",\"-\",\":\",2)", txt("a-b:c")),
        ("=TEXT(4.5,\"0.00\")", txt("4.50")),
        ("=TRIM(\"  a   b  \")", txt("a b")),
        ("=VALUE(\"12.5%\")", num(0.125)),
        ("=VALUE(\"nope\")", err("#VALUE!")),
        // --- Dates & times ---
        ("=DATE(2024,2,29)", date("2024-02-29")),
        ("=DATEVALUE(\"2024-01-15\")", num(45306.)),
        ("=DATEVALUE(\"15 Jan 2024\")", num(45306.)),
        ("=DATEVALUE(\"2024/01/15\")", num(45306.)),
        ("=DATEVALUE(\"bad\")", err("#VALUE!")),
        ("=DATEVALUE(123)", err("#VALUE!")),
        ("=DATEDIF(DATE(2023,1,1),DATE(2024,2,1),\"M\")", num(13.)),
        ("=DATEDIF(DATE(2024,1,31),DATE(2024,3,1),\"MD\")", num(-1.)),
        ("=DATEDIF(DATE(2020,2,29),DATE(2023,3,1),\"MD\")", num(0.)),
        ("=DATEDIF(DATE(2020,2,29),DATE(2023,3,1),\"YD\")", num(0.)),
        ("=DATEDIF(DATE(2024,2,29),DATE(2025,2,28),\"YD\")", num(365.)),
        ("=DAY(DATE(2024,2,29))", num(29.)),
        ("=DAYS(DATE(2024,3,1),DATE(2024,2,28))", num(2.)),
        ("=EDATE(DATE(2024,1,31),1)", date("2024-02-29")),
        ("=EOMONTH(DATE(2024,2,10),0)", date("2024-02-29")),
        ("=TIME(12,30,45)", close(45045. / 86400., 1e-12)),
        ("=HOUR(TIME(12,30,45))", num(12.)),
        ("=MINUTE(TIME(12,30,45))", num(30.)),
        ("=SECOND(TIME(12,30,45))", num(45.)),
        ("=SECOND(\"2024-01-15T08:15:33\")", num(33.)),
        ("=MONTH(DATE(2024,5,1))", num(5.)),
        ("=YEAR(DATE(2024,5,1))", num(2024.)),
        ("=WEEKDAY(DATE(2024,1,1),2)", num(1.)),
        ("=WEEKNUM(DATE(2024,1,8),2)", num(2.)),
        ("=WEEKNUM(DATE(2024,1,7),1)", num(2.)),
        ("=WEEKNUM(DATE(2023,1,1),21)", num(52.)),
        ("=ISOWEEKNUM(DATE(2023,1,1))", num(52.)),
        ("=ISOWEEKNUM(DATE(2024,1,1))", num(1.)),
        ("=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,7))", num(5.)),
        ("=WORKDAY(DATE(2024,1,5),1)", date("2024-01-08")),
        ("=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),0)", num(0.5)),
        ("=YEARFRAC(DATE(2024,2,29),DATE(2024,3,31),0)", close(31. / 360., 1e-10)),
        ("=YEARFRAC(DATE(2023,2,28),DATE(2024,2,29),0)", num(1.)),
        ("=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),1)", close(182. / 366., 1e-10)),
        ("=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),2)", close(182. / 360., 1e-10)),
        ("=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),3)", close(182. / 365., 1e-10)),
        ("=YEARFRAC(DATE(2023,1,31),DATE(2023,3,31),4)", close(1. / 6., 1e-10)),
        ("=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),9)", err("#NUM!")),
        ("=ISNUMBER(TODAY())", boolean(true)),
        ("=ISNUMBER(NOW())", boolean(true)),
        // --- References, dynamic arrays, whole rows ---
        ("=COLUMN(C2)", num(3.)),
        ("=COLUMNS(A2:C4)", num(3.)),
        ("=ROW(C5)", num(5.)),
        ("=ROWS(A2:C4)", num(3.)),
        ("=INDIRECT(\"A3\")", txt("Dublin")),
        ("=OFFSET(A1,1,1)", num(10.)),
        ("=SUM(2:2)", num(45322.)),
        ("=SUM(2:3)", num(90695.)),
        ("=COUNT(2:2)", num(4.)),
        ("=SUM(D8:H8)", num(15.)),
        ("=SUM(FILTER(B2:B6,A2:A6=\"Cork\"))", num(50.)),
        ("=CONCAT(SORT(A2:A4))", txt("CorkDublinGalway")),
        ("=CONCAT(UNIQUE(A2:A6))", txt("CorkDublinGalwayAthens")),
        ("=SUM(SEQUENCE(2,2))", num(10.)),
        ("=CONCAT(TRANSPOSE(A2:B3))", txt("CorkDublin1020")),
        // --- Finance ---
        ("=PV(0,12,-100)", num(1200.)),
        ("=FV(0,12,-100)", num(1200.)),
        ("=PMT(0,5,100)", num(-20.)),
        ("=IPMT(0.1,1,5,1000)", num(-100.)),
        ("=PPMT(0,1,5,100)", num(-20.)),
        ("=NPER(0,-50,300)", num(6.)),
        ("=NPV(0,B2:B6)", num(150.)),
        ("=ROUND(IRR(B8:C8),5)", num(0.1)),
        ("=ROUND(RATE(1,0,-100,110),5)", num(0.1)),
        // --- Error propagation ---
        ("=A9+5", err("#DIV/0!")),
        ("=B9+5", err("#N/A")),
        ("=C9+5", err("#VALUE!")),
        ("=D9+5", err("#NUM!")),
        ("=SUM(A9:D9)", err("#DIV/0!")),
        ("=LEFT(A9,2)", err("#DIV/0!")),
        ("=UPPER(C9)", err("#VALUE!")),
    ];

    // Verify every autocomplete function name in functions.ts is covered.
    let ts_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/spreadsheet/functions.ts");
    let ts = std::fs::read_to_string(&ts_path).expect("read functions.ts");
    let list = ts.split('`').nth(1).expect("list");
    let fn_names: Vec<&str> = list.lines().filter_map(|line| Some(line.split_once('|')?.0)).collect();
    assert!(fn_names.len() > 100, "{fn_names:?}");
    let missing: Vec<&&str> = fn_names
        .iter()
        .filter(|name| {
            let token_fn = format!("{}(", name);
            !cases.iter().any(|(f, _)| {
                let upper = f.to_ascii_uppercase();
                upper.contains(&token_fn) || (matches!(**name, "TRUE" | "FALSE") && upper.contains(**name))
            })
        })
        .collect();
    assert!(missing.is_empty(), "Missing functions in matrix: {missing:?}");

    // Place formulas in rows 12.. and column J so whole-row (2:2, 2:3) and
    // whole-column (A:A, B:B) references over the fixture stay isolated.
    const FIRST_EDIT_ROW: usize = 12;
    let edits: Vec<_> = cases
        .iter()
        .enumerate()
        .map(|(i, (f, _))| json!({"row": FIRST_EDIT_ROW + i, "column": 10, "kind": "formula", "value": f}))
        .collect();
    let (reply, _) = save(&book, "matrix.xlsx", "Data", Value::Array(edits)).unwrap();
    let results = reply["results"].as_array().unwrap();
    assert_eq!(results.len(), cases.len());

    println!("| # | Formula | Our result | Expected (Excel) | Match |");
    println!("| --- | --- | --- | --- | --- |");
    let mut mismatches = Vec::new();
    for (i, (formula, expected)) in cases.iter().enumerate() {
        let cell = results
            .iter()
            .find(|c| c["row"].as_u64() == Some((FIRST_EDIT_ROW + i) as u64))
            .expect("result row");
        let ok = matches_expect(cell, *expected);
        let got = format_actual(cell);
        let want = format_expect(*expected);
        println!(
            "| {} | `{}` | `{}` | `{}` | {} |",
            i + 1,
            formula,
            got,
            want,
            if ok { "PASS" } else { "FAIL" }
        );
        if !ok {
            mismatches.push(format!("#{} {formula}: got {got}, expected {want}", i + 1));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} formula mismatch(es):\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}
