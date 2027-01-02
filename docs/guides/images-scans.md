# Pictures, scans and text recognition (OCR)

[Features](../tools.md) / **Pictures & scans** · Windows, macOS & Linux · On this computer

Make scanned PDFs searchable in 60 bundled languages, straighten phone photos of paper, resize photos to exact upload rules, remove backgrounds and scan from hardware on macOS and Linux.

![Four corner handles around a photographed page before straightening](../screenshots/scan.webp)

## Image Studio {#image-studio}

<AvailabilityNotice min="1.10.0" />

Choose **Image Studio** on Home and open a picture. To finish a quick job, search for **Crop image** or **Resize image** to go straight to that control.

![Image Studio with a picture on the canvas and its adjustment controls](../screenshots/image-studio.webp)

1. Choose **Adjust**. Try **Auto enhance** and change the strength while you look at the picture. The graph shows how much of the preview is dark or bright.
2. Choose **Annotate** to add text, pictures or shapes. Use **Layers** to pick an item, change its order, hide it or lock it in place. Select several to align or move them together.
3. For private information, use an opaque cover. Check every cover again after turning or cropping the picture. If a change would lose a cover, the editor stops. Keep marked pictures out of Batch.
4. Choose **Compress & export** to set the format and size limit. If a format cannot keep the limit, choose a compatible format or remove the limit yourself. Choose **Compare** and inspect the finished copy before saving.

### Continue editing later

On a saved picture, choose **Project → Save project** and give the file a new name ending in `.qhstudio`. Keep the original and placed pictures unchanged. Open the same original, choose **Project → Open project**, then select all the placed pictures together if asked. A project keeps the text and settings, including hidden items. Send the exported copy to others.

## Make a scan searchable (OCR) {#make-a-scan-searchable}

Add an invisible text layer to scanned letters, receipts or handouts so you can search and copy names and numbers.

- **Tool:** **PDF Studio → Scan & read → Recognise text** (run **Straighten a page photo** first for angled phone pictures)
- **Requirements:** Printed or typeset text (handwriting is not supported). 60 languages come bundled; add rarer languages offline in **Settings → Text recognition**.

1. Open **Recognise text** and add your PDF (even if it was not suggested — a file can mix typed and scanned pages).
2. Select **Languages in the document**. Leave **Redo earlier recognition** off to work only on pages without text.
3. Choose **Recognise text**, then **Save as…**. Open the saved PDF and search for a word visible on a scanned page.

Text recognition can misread names or small/shadowed print. Use **Review recognised text** to review uncertain words, or **Export text and positions** to export words with their page coordinates before relying on them. [OCR language tests](../recognition.md)

## Scan directly from a scanner {#scan-from-a-device}

Scan single pages, two-sided ID cards (placed on one A4/Letter sheet), receipts or books straight from a connected local scanner.

- **Tool:** **All tools → Scan from a device**
- **Platform availability:**
  - **macOS and Linux:** Needs the free **SANE** scanner software, which you install yourself. Scanners on a network are not searched.
  - **Windows:** **Not available yet.** Scan with your scanner’s own app or take a phone photo, then open the file in QuireHut.

Use **Test connection** to check scanner options without feeding a sheet, and choose PDF, searchable PDF, PDF/A or image output. [Full scanner reference](../help.md#scan-from-a-device)

## Resize an image or prepare an ID photo {#resize-an-image}

Save photos at exact pixel dimensions — such as a 1200 × 630 web banner or a 600 × 600 px ID portrait under 200 KB.

- **Tool:** **All tools → Resize image**
- **Input / output:** JPG, PNG, WebP, AVIF, TIFF, GIF, BMP → resized copy (Camera RAW is not supported; opening HEIC photos depends on your system)

1. Open **Resize image** and choose your photo. Pick a preset under **Ready-made sizes** (such as **ID photo upload, 600 × 600 px JPG under 200 KB**) or enter custom dimensions in **px**, **%**, **mm**, **cm** or **in**.
2. If width and height change together, select the link between **Width** and **Height** to set each one yourself. Choose **Fill and crop** to trim edges cleanly or **Add borders** to keep the whole picture.
3. Under **Export**, confirm the output format, optional **Size limit** and whether photo location details are stripped (location is removed by default). Changing the format clears the size limit.
4. Choose **Save a copy** and verify the saved dimensions and byte size before uploading.

## Compress, convert, edit and clean photos {#compress-and-clean-photos}

- **Compress image:** Shrink JPG, PNG or WebP files toward a target file size and inspect pixel-level changes at 100%, 200% or 400% with **Divider**, **Side by side** or **Difference** view.
- **Convert image** lets you switch between JPG, PNG, WebP, AVIF, TIFF, GIF, BMP and ICO with clear warnings if transparency, animation or HDR changes.
- **Crop image, Rotate and flip, Light and colour & Text, shapes and blur:** Trim edges, rotate or mirror photos, adjust exposure and colour, or add callouts and solid/blurred areas inside the picture editor.
- **Straighten a page photo & Clean up scans:** Drag corners around a photographed page, level skew and remove punch holes or dark borders.
- **Contact sheet & Remove photo details:** Arrange a folder of pictures onto a printable sheet, or strip GPS location and camera metadata into a clean copy.

![A divider compares the original portrait and the smaller JPG in Compress image](../screenshots/compress.webp)

## Remove background and enlarge pictures {#remove-background-and-enlarge}

- **Remove background:** Uses a model that comes with the app (or green/blue wall removal) plus a manual brush and **Clean soft edges** to cut out subjects. Hair, glass and smoke may need brush touch-ups.
- **Enlarge and restore:** Included, with nothing to download. A large picture can take several minutes. Fine detail is invented — never rely on enlarged images for faces, small print, ID photos or evidence.

---

**Related guides:** [PDF Studio](pdfs.md) · [Supported image formats](../formats.md#pictures) · [Picture limitations](../limitations.md#pictures-and-scans)
