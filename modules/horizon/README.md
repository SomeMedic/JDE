# Horizon

Horizon is an optional browser for JDE on Apple silicon. Install Horizon 0.2.0 from the signed catalog for JDE 0.2.0. WebKit renders pages inside the editor.

## Start browsing

Open a project you trust, choose **Modules → Horizon → Install**, and review the publisher and permissions. The module requests an interactive tab, project reads and outbound network access. Only grant these permissions to a publisher you trust. The module has no project write, process execution or Git grant.

Use the address field to open a website, enter a development address such as `localhost:5173`, or search the web. Enter an explicit protocol for sites that use plain HTTP. Text searches are sent to the selected search provider. Switch between Files and Horizon in the same sidebar.

| View | Workflow |
| --- | --- |
| Panorama | Browse tabs, revisit bookmarks and history, or open a local server. |
| Side by side | Keep the site visible while you edit its source in JDE. A development server with hot reload can reflect changes immediately. Otherwise reload the page after saving. |
| Inspector | Compare desktop and phone layouts, pick an element, and examine styles, request timings, console output and storage information. Use the source action when a local site exposes a matching project path. |

Horizon suggests loopback addresses from recognized development commands in the project's root `package.json`. It looks at `dev`, `start`, `serve`, `preview` and `storybook`. The suggestions do not verify that a server is listening. Start the server yourself and check the actual port in the terminal. If needed, save a custom loopback address. Horizon never runs package scripts to discover servers.

## Keyboard shortcuts

| Action | Shortcut on Mac |
| --- | --- |
| Focus the address field or find text on the page | ⌘L or ⌘F |
| Open, close or reopen a tab | ⌘T, ⌘W or ⇧⌘T |
| Switch between tabs | ⌃Tab or ⌃⇧Tab |
| Go back or forward | ⌘[ or ⌘] |
| Reload or toggle a bookmark | ⌘R or ⌘D |
| Zoom in, zoom out or reset the scale | ⌘=, ⌘− or ⌘0 |
| Toggle the inspector | ⌥⌘I |

With focus inside Horizon, **⌘W** closes a browser tab and returns focus to the address field. Closing the last one leaves the start page open. Use the × on the JDE editor tab to close Horizon. **Escape** from the address field returns to the website or the start page search box.

## Local data

The module keeps its browser library outside the repository. The JDE broker separates snapshots by profile, signed publisher, module and canonical project directory. A different path, including another folder with the same name, has a separate library. An older window cannot silently replace a newer snapshot.

- Session restore saves tab titles, addresses and the active tab. Disabling it keeps the current tabs open and starts the next session with a blank tab.
- Turning off history removes history entries on the next successful save. Bookmarks, saved servers and restored tabs have separate lifetimes.
- The library accepts up to 16 tabs, 300 bookmarks, 32 saved servers and 500 history entries within a shared size limit. The oldest history expires first. If saved items alone fill the library, close tabs or remove bookmarks before saving.
- Browser metadata can contain personal data. Avoid sensitive URLs or titles. Horizon rejects addresses containing login credentials and removes common sign-in callback parameters from saved URLs. It cannot recognize every secret in a path or page title. Treat the profile as private.
- Site data belongs to WebKit. Clearing the module's navigation history does not sign you out of websites. A second viewport can trigger additional page loads. Use test accounts for pages with side effects.

On macOS 14 and later, tabs share a persistent WebKit store for the project, profile and publisher. Older systems use a temporary store. Clearing site data and clearing history are separate actions. Downloads use a macOS save dialog. The activity list lasts for the session. Closing Horizon leaves saved files on disk.

## Module links

In JDE 0.2.0, [enable both modules](../../docs/modules.md#work-across-modules) in the same profile and open a trusted project.

Open a published service from Buran to view its loopback address in a new Horizon tab or return to an existing tab. In **Bookmarks**, select **Link bookmark to Mission** to attach a bookmark by reference. Following the link in Mission highlights the saved bookmark for review.

In the inspector, select a network entry and choose **Open in Voyager** to prepare a draft. Resource Timing does not report the HTTP method, so check the suggested GET or select another method. The draft includes only the selected method, origin and path. Both modules explain that query parameters, the URL fragment, headers, cookies and body are omitted. Horizon skips addresses that may have been truncated. Review the request in Voyager before sending.

## Inspector limits

The phone view has its own page load and viewport. It does not emulate mobile hardware or mirror form input. The element tree shows up to 116 main-frame nodes and can follow an element picked on the page. Edited styles affect the current document until reset or reload. Use the code editor to make lasting changes.

The inspector reports information exposed to its page probes. WebKit and the site's timing policies can limit network details. Storage inspection omits values. Production bundles or transformed routes may not expose a source path that JDE can resolve.

See [Verification](VERIFICATION.md) for local checks and [Third-party notices](THIRD-PARTY-NOTICES.txt) for the module binary.
