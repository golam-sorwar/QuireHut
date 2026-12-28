"""Write synthetic inputs for the workspace workflows to their temporary folder."""
import csv
from datetime import date, timedelta
import json
from pathlib import Path
import sys

from docx import Document
from openpyxl import Workbook
from openpyxl.styles import Font, PatternFill
from pptx import Presentation

out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)

book = Workbook()
sheet = book.active
sheet.title = "Orders"
sheet.merge_cells("A1:F1")
sheet["A1"] = "Campus orders"
sheet["A1"].font = Font(bold=True, size=16)
sheet["A1"].fill = PatternFill("solid", fgColor="DCEFE4")
sheet["A3"] = "Order"
sheet["B3"] = "Campus"
sheet["C3"] = "Reference"
sheet["D3"] = "Ordered"
sheet["E3"] = "Units"
sheet["F3"] = "Total"
sheet.column_dimensions["C"].width = 24
sheet.column_dimensions["D"].width = 16
sheet.freeze_panes = "B4"
with (out / "orders.csv").open("x", encoding="utf-8", newline="") as file:
    writer = csv.writer(file)
    writer.writerow(["Order", "Campus", "Reference", "Ordered", "Units", "Note"])
    for i in range(86):
        row = i + 4
        order = f"{127 + i:06d}"
        campus = "Cork" if i % 4 == 0 or i in (3, 5) else "Dublin"
        reference = str(9012345678901234567 + i)
        ordered = date(2024, 2, 29) + timedelta(days=i)
        units = 1 + i % 9
        sheet.append([order, campus, reference, ordered, units, f"=E{row}*2"])
        # Keep the numeric token exact. Formatting a large integer as a float loses digits.
        sheet[f"C{row}"].data_type = "n"
        note = "Bring a pen.\nMeet in the hall." if i == 0 else ""
        writer.writerow([order, campus, reference, ordered, units, note])
archive = book.create_sheet("Archive")
archive.sheet_state = "hidden"
archive.append(["Order", "Units"])
archive.append(["000126", 2])
archive.row_dimensions[2].hidden = True
archive.column_dimensions["B"].hidden = True
book.save(out / "orders.xlsx")

letter = Document()
letter.add_heading("Welcome", level=1)
letter.add_paragraph("Good morning.  Dia dhuit.  مَرْحَبًا  স্বাগতম")
letter.add_page_break()
letter.add_heading("Meeting place", level=1)
letter.add_paragraph("Meet at the Lantern entrance after lunch.")
letter.save(out / "letter.docx")

deck = Presentation()
for title, text in [("Campus briefing", "Cork and Dublin"), ("Orders", "Collect your order in the hall.")]:
    slide = deck.slides.add_slide(deck.slide_layouts[0])
    slide.shapes.title.text = title
    slide.placeholders[1].text = text
deck.save(out / "briefing.pptx")

description = {
    "openapi": "3.0.3",
    "info": {"title": "Campus orders", "version": "1.0"},
    "paths": {"/orders": {"get": {"responses": {"200": {"description": "Orders on this computer"}}}}},
}
(out / "orders-api.json").write_text(json.dumps(description, indent=2), encoding="utf-8")
