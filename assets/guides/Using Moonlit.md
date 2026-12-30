# Using Moonlit

## Insert with a slash

Click the blank line below this paragraph in the editor. Type `/` to see the menu, then type `todo` and press **Return**. Moonlit inserts a checklist.


Try these on an empty line, then press **Return**.

- `/bullet` or `/numbered` starts a list.
- `/table 3x2` creates three columns and two rows below the headings.
- `/link` or `/image` inserts a template.
- `/drawing` or `/drawing-link` embeds or links an Excalidraw drawing.
- `/code` adds a code block.

In a list, press **Return** for another item or **Return** twice to finish. **Tab** indents an item. **Shift+Tab** moves it back.

## Write and preview

Use the buttons at the top right or hold Command (⌘) and press a number.

- **⌘1** shows just the editor.
- **⌘2** shows the editor and live preview together.
- **⌘3** shows the finished page.

Select a word and press **⌘B** for bold or **⌘I** for italics. Undo with **⌘Z**.

## Save and find notes

Press **⌘T** for a blank tab and **⌘S** to save. Once saved, paste a screenshot into the editor to add it to the note.

Choose **File → Open Folder…**, then press **⌘K** to find a note by name. Type `#` to find a heading or `>` to search commands.

## Export notes and drawings

Choose **File → Export** for HTML, PDF or Word. In a drawing, **… → Export** also offers PNG and SVG. Exporting the open drawing includes your latest edits and leaves the original file unchanged.

In a note, use a fenced `mermaid` code block or embed a local drawing with `![Sketch|480](assets/sketch.excalidraw)`. The optional `|480` sets the width in pixels. Save changes to the linked drawing before exporting the note.

The exported diagrams work offline. For a Mermaid image node, use `A@{ img: "assets/logo.png", label: "Logo", w: 64, h: 64 }`. Keep its image in the note’s folder or a subfolder. Remote images and HTML `<img>` labels are unsupported.

If Moonlit can’t render a diagram, it warns you and keeps the Mermaid source or marks the missing drawing in the document. In HTML, PDF and Word, Excalidraw pictures include only the pixels inside their crop, rounded corners and frame.
