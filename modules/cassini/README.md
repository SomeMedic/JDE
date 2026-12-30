# Cassini

Cassini is JDE's optional, read-only document viewer for macOS on Apple silicon. It runs in a separate process. The document libraries are compiled into the module, so installing the editor alone adds no PDF or Office parser.

In JDE 0.2.0, choose **Modules → Cassini → Install** in a trusted local project. Review the permissions for the interactive tab and document access. For local builds, see [Verification](VERIFICATION.md).

## Read a project document

Open a local folder you trust. Choose **Modules → Cassini → Open** to browse the folder and resume a recent document. With the signed module installed and enabled, you can also click a supported document in Files or press Enter on it. An explicit file association takes priority. In a multi-root project Cassini uses the first local workspace root.

| View | How to use it |
| --- | --- |
| Atlas | Use the JDE sidebar to switch between page thumbnails, the outline, bookmarks and search results. The folder button opens the document library. |
| Spread | Read the cover on its own, then turn two pages at a time. Click either sheet to select the page for a bookmark. Use the floating controls to return to Atlas. |
| Side by Side | Keep a source file on the left and the document on the right. If there is no source tab, JDE opens an empty editor for notes. Returning to Atlas only reverses a split that Cassini created and that is still in its original position. |

Enter a page number or use the arrow keys, Page Up, Page Down, Home and End. Select text and use the normal Copy command. Focus the document and press **⌘F** to search. Use Enter and Shift+Enter to cycle through results. Escape closes search or returns to Atlas. Use the zoom menu for fit width, fit page or a fixed scale. **⌘+**, **⌘−** and **⌘0** change or reset zoom while the reader has focus.

Select **+** beside the search result count to center the current match at 100% or keep a higher zoom. The zoom shortcuts also work while typing in the search field.

The module remembers up to 48 documents per project, including the page, scroll position, layout, zoom, last query, result and up to 512 bookmarks per document. Choose **Reload Document** after changing a file on disk. If the content has changed, Cassini clears stale search and scroll positions and asks you to check your bookmarks. Removing a document from the recent list removes its reading state and leaves the original file intact.

## Links to Mission

In JDE 0.2.0, [enable Mission and Cassini](../../docs/modules.md#work-across-modules) in the same profile. Choose **More Actions → Link Page to Mission Task** to share a project-relative path, page number, file fingerprint and short label. Document contents stay in Cassini. The fingerprint helps detect changes and can also change when the reader is updated.

If a document has changed, the page is missing or the link predates version checks, Cassini asks which page to open. For a missing file, choose another document from the project library. Opening a replacement leaves the task unchanged. Attach the new page from **More Actions** to update the task.

## Formats and limits

| Format | What to expect |
| --- | --- |
| PDF | Raster pages, outline entries where available and a selectable text layer. Scanned pages without text remain images. Cassini has no OCR. Some fonts, forms or complex graphics may render differently. |
| DOC | Word 97–2003 main text, basic formatting, tables, page breaks and supported inline pictures. Floating objects, headers, notes and older Word formats have limited support. |
| DOCX and ODT | Paginated text, headings, lists, tables and supported embedded raster images. Page breaks and typography can differ from Word or LibreOffice. |

For exact layout, use a PDF exported by the author. Protected, damaged or unusually complex files may be refused. Documents are limited to 64 MiB and 20,000 pages. The search list holds up to 10,000 matches. Individual image, archive, text, raster and message limits also apply.

## Privacy and permissions

The signed manifest requests `interactive` and `read_documents`. The host lists permitted directories and document names and reads matching files within the trusted project. This is a project-wide document permission. It also grants access to the module's private, revisioned reading list in the local profile. That list includes queries and relative paths, so use a separate profile when working with sensitive documents.

The viewer has no project write, upload, outbound network, process or credential grant. It reads embedded content as data, ignores macros, scripts and embedded executables, and never fetches linked resources. The module does not install Office, LibreOffice or a background service.

See [third-party notices](THIRD-PARTY-NOTICES.txt) for the libraries in the executable.
