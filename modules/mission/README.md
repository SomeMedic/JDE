# Mission

Mission 0.2.0 is an optional personal task tracker for JDE 0.2.0 on Apple silicon. JDE downloads Mission separately from the signed catalog for your release. No account or remote tracker is needed to use a board.

## Start a project

Open a local folder whose contents you trust. Choose **Modules → Mission → Install**, review the publisher and permissions, then choose **Install and Open Mission**. A project trust decision is separate. Choose **Pin** in Mission’s Panorama details if you want its Orbit icon on the activity bar.

A new project starts empty. Open Mission settings to choose a project name and a task prefix such as `ATL`. The prefix changes how existing task numbers appear. It does not rename existing branches. Create a sprint with a date range and goal, open **New task**, or import an export from Linear.

| View | What to do |
| --- | --- |
| Overview | Check the sprint goal and time left, continue an unblocked task, plan today and tomorrow, and compare actual remaining work with a straight-line plan. |
| Board | Drag a card between stages. Use manual sorting to reorder within a stage. Edit a card to set a status without dragging. |
| List | Search descriptions, comments, checklists, labels and code links. Select rows for a bulk update or archive. Use the bookmark to save filters, scope, order and layout. |
| Focus | Update a task, work through its checklist, add comments, and see related and blocking tasks. Preview a linked text file when space allows or open it in the editor. |

Use **N** for a new task, **/** for search, **⌘ Z** to undo, **⇧ ⌘ Z** to redo and **Esc** to dismiss a form or return from Focus. These shortcuts apply inside the module when a text field or dialog does not own the key.

## Organize work

- The navigator shows the current project, favorites, sprints, labels and saved views. The workbench keeps Files and Mission in the same sidebar. Use the sprint menu to switch sprints or move unfinished work to another sprint or the backlog when closing one.
- Today includes overdue and due-today work as well as undated work in progress. Completed and canceled tasks leave the daily agenda. Archived tasks are available from settings. Canceled tasks do not count toward sprint progress.
- A task may wait for other tasks or simply be related to them. Related links are symmetric. Blocking relationships cannot form cycles. A blocker changes the recommendation order and remains visible on the board.
- Use **Save as template** in Focus to copy the title, description, priority, estimate, labels and checklist. New tasks from the template start with unchecked steps and no inherited code links, comments or dependencies.
- Open a task to link project-relative files, a local branch or commits. The Git permission allows the host broker to inspect the repository and create a local branch at HEAD on request. The working branch stays selected. Undo removes the link and leaves the Git branch intact. Apollo is optional.
- The interface follows the editor’s English or Russian locale. The data stays in the language you typed.

## Link work across modules

With [Apollo enabled](../../docs/modules.md#work-across-modules) in JDE 0.2.0, choose **Create in Apollo** under **Links** to review and edit a proposed branch name. Apollo creates a local branch only after confirmation, without switching away from your current branch. Return to Mission to confirm the link. If you have another repository selected in Apollo, select the project root first.

Use the Mission action in another module to pick an existing task or create one. Review the label before saving. Mission stores a module name, resource type, reference and display label in the board and its JSON backups. Opening a reference takes you to the source module in the same project. Unlinking a resource leaves it intact. Repeated links to the same resource are ignored. Each task can hold up to 64 module references in addition to its Git commits, primary branch and files.

## Import from Linear

In Mission settings choose **Import Linear CSV** and paste an [issue export](https://linear.app/docs/exporting-data) with a Title column. Commas, semicolons and tabs are supported. Inspect the preview, counts and warnings, then confirm. Imported issues are added to the local project. The import does not change existing tasks or contact Linear.

Mission maps status, priority, due date, estimate, labels and archive state where possible. It preserves the source ID and additional data such as assignee and cycle in the description. Imported text never creates branches or opens files. Repeated IDs are skipped as long as the original `Linear ID` line remains at the start of the description. Rows without IDs can produce duplicates. Undo immediately to reverse a completed import.

This is a local migration, with no shared team inbox, live synchronization, cloud attachments or remote notifications.

## Storage and recovery

The host uses the JDE profile, module ID, signing key and canonical project directory to locate a board. It stores no project management files in the working tree. Two same-named folders at different paths have separate boards. Moving a folder, changing profiles or switching publishers can therefore open an empty board. Export before moving.

**Export JSON** saves a full board backup. For large boards, select and copy the JSON into a local UTF-8 file. Backups include task text, comments and links. File contents and Git objects are excluded. Treat the JSON as private data. **Restore** validates pasted JSON and asks before replacing the board. Undo history lives in the active session only. Reloading or closing the session clears it.

A stale save fails if another tab wrote first. Copy any unsaved text, reload the latest board and reapply your changes. If a branch was created just before a conflict, link the existing branch after reload. The module never retries Git creation automatically.

Limits per board are 8 MiB of compact JSON, 10,000 tasks, 1,024 sprints, 256 labels, 128 saved views and 128 templates. A bulk change accepts up to 1,000 selected tasks. Activity keeps the last 512 events. Historical progress is limited to recorded events. Undo and redo each retain at most 30 snapshots with a 16 MiB budget.

See [verification](VERIFICATION.md), the [SDK guide](../../docs/modules.md) and [third-party notices](THIRD-PARTY-NOTICES.txt).
