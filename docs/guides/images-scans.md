# Pictures, scans and text recognition (OCR)

[Features](../tools.md) / **Pictures & scans** · Windows, macOS & Linux · 100% offline

Make scanned PDFs searchable in 60 bundled languages, straighten phone photos of paper, resize photos to exact upload rules, remove backgrounds locally and scan from hardware on macOS and Linux.

![Four corner handles around a photographed page before straightening](../screenshots/scan.webp)

## Make a scan searchable (OCR) {#make-a-scan-searchable}

Add an invisible text layer to scanned letters, receipts or handouts so you can search and copy names and numbers.

- **Tool:** **All tools → Recognise text** (run **Straighten a page photo** first for angled phone pictures)
- **Requirements:** Printed or typeset text (handwriting is not supported). 60 languages come bundled; add rarer languages offline in **Settings → Text recognition**.

1. Open **Recognise text** and add your PDF (even if it was not suggested — a file can mix typed and scanned pages).
2. Select **Languages in the document**. Leave **Redo earlier recognition** off to work only on pages without text.
3. Choose **Recognise text**, then **Save as…**. Open the saved PDF and search for a word visible on a scanned page.

Text recognition can misread names or small/shadowed print. Use **Check recognised text** to review uncertain words, or **Text and positions from scans** to export words with their page coordinates before relying on them. [OCR language tests](../recognition.md)

## Scan directly from a scanner {#scan-from-a-device}

Scan single pages, two-sided ID cards (placed on one A4/Letter sheet), receipts or books straight from a connected local scanner.

- **Tool:** **All tools → Scan from a device**
- **Platform availability:**
  - **macOS and Linux:** Needs the free **SANE** scanner software, which you install yourself. Scanners on a network are not searched.
  - **Windows:** **Not available yet.** Scan with your scanner’s own app or take a phone photo, then open the file in QuireHut.

Use **Test connection** to check scanner options without feeding a sheet, and choose PDF, searchable PDF, PDF/A or image output. [Full scanner reference](../help.md#scan-from-a-device)

## Resize an image or prepare an ID photo {#resize-an-image}

Save photos at exact pixel dimensions — such as a 1200 × 630 web banner or a 600 × 600 px ID portrait under 200 KB — without uploading personal photos.

- **Tool:** **All tools → Resize image**
- **Input / output:** JPG, PNG, WebP, AVIF, TIFF, GIF, BMP → resized copy (Camera RAW is not supported; opening HEIC photos depends on your system)

1. Open **Resize image** and choose your photo. Pick a preset under **Ready-made sizes** (such as **ID photo upload, 600 × 600 px JPG under 200 KB**) or enter custom dimensions in **px**, **%**, **mm**, **cm** or **in**.
2. If width and height change together, select the link between **Width** and **Height** to set each one yourself. Choose **Fill and crop** to trim edges cleanly or **Add borders** to keep the whole picture.
3. Under **Export**, confirm the output format, optional **Size limit** and whether photo location details are stripped (location is removed by default). Changing the format clears the size limit.
4. Choose **Save a copy** and verify the saved dimensions and byte size before uploading.

## Compress, convert, edit and clean photos {#compress-and-clean-photos}

- **Compress image:** Shrink JPG, PNG or WebP files toward a target file size and inspect pixel-level changes at 100%, 200% or 400% with **Divider**, **Side by side** or **Difference** view.
- **Convert:** Switch between JPG, PNG, WebP, AVIF, TIFF, GIF, BMP and ICO with clear warnings if transparency, animation or HDR changes.
- **Crop image, Rotate and flip, Light and colour & Text, shapes and blur:** Trim edges, rotate or mirror photos, adjust exposure and colour, or add callouts and solid/blurred areas inside the picture editor.
- **Straighten a page photo & Clean up scans:** Drag corners around a photographed page, level skew and remove punch holes or dark borders.
- **Contact sheet & Remove photo details:** Arrange a folder of pictures onto a printable sheet, or strip GPS location and camera metadata into a clean copy.

![A divider compares the original portrait and the smaller JPG in Compress image](../screenshots/compress.webp)

## Remove background and enlarge pictures {#remove-background-and-enlarge}

- **Remove background:** Uses a bundled local model (or green/blue wall removal) plus a manual brush and **Clean soft edges** to cut out subjects offline. Hair, glass and smoke may need brush touch-ups.
- **Enlarge and restore:** Included, and works offline. A large picture can take several minutes. Fine detail is invented — never rely on enlarged images for faces, small print, ID photos or evidence.

---

**Related guides:** [PDFs & forms](pdfs.md) · [Supported image formats](../formats.md#pictures) · [Picture limitations](../limitations.md#pictures-and-scans)
