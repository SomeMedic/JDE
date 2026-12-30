# Pioneer

Pioneer 0.2.0 brings SSH, SFTP and local port forwarding to a single JDE tab on Apple silicon. Install it separately from Panorama in JDE 0.2.0.

## Connect

1. Open a project whose files you intend to use in transfers. Choose **Modules → Pioneer → Install** in a build with a signed Pioneer catalog. Review the publisher and permissions. Grant project trust only if you trust the code in the folder.
2. Choose **New connection** or click **+** beside **Connections**. Enter a name, host, SSH port and username. The group and platform are display settings. Enable **Confirm before connecting** for production machines.
3. Get the SHA-256 fingerprint from the administrator through an independent channel. Compare it with **Get fingerprint** before saving. The lookup itself cannot verify who controls the host. If a key changes, Pioneer refuses the connection until you verify the replacement and update the profile.
4. Select the server. Enter a password or a private SSH key and optional passphrase. **Save in macOS Keychain** is optional. The saved credential belongs to the current JDE profile, publisher, connection ID, host, port, user and pinned key. To remove it, open the connection menu and choose **Forget credentials**.

## Work on the server

Use **Tab** to focus the navigation bar. **Left** and **Right** move between available views. **Home** and **End** jump to the first and last view. **Enter** or **Space** opens the selected view. On narrow screens the focused icon shows its name. **Escape** hides the hint.

**Overview.** The JDE sidebar lists groups, servers and bookmarks. The current connection appears in the tab. The dashboard samples the host over SSH while the overview is visible. CPU and network rates need two samples. Linux and macOS supply different counters. Unavailable values stay blank. **Open project** opens a remote directory in the Files view and remembers the path. It does not mount the server or run the local extension host there.

**Terminal.** Open a shell at the home directory or from a bookmarked folder. Up to eight PTYs share the SSH connection. A project shell needs a POSIX shell. Commands in Favorites are stored with the profile, so keep secrets out of them. The port dock stays available below the terminal.

**Files.** The left pane is the current trusted local project. The right pane uses SFTP. Choose a file or folder, check its destination and follow the queue. Canceling a directory transfer keeps completed files. Transfers create new destinations and refuse existing files. Remote file actions include renaming, creating directories and deleting individual items. Use the terminal for administrative operations.

Double-click a remote UTF-8 file up to 192 KiB to edit it. Save with **⌘S** or **Ctrl+S**. Pioneer compares the original digest again before replacing the file. A conflict keeps your draft in the tab and offers **Save a copy** or **Reload**. Replacing an existing file requires the server's POSIX rename extension. Another writer can still race the last check. Replacement preserves ordinary mode bits but may change ownership, extended attributes or ACLs. Use server-side version control for important files.

**Ports.** Define up to 16 local forwards. A listener binds to `127.0.0.1` on this Mac and reaches the destination from the remote host. Other local processes can use the listener. Turn off the toggle when finished. Saved definitions do not automatically open listeners on reconnect.

## Module links

In JDE 0.2.0, [enable both modules](../../docs/modules.md#work-across-modules) in the same profile and open a trusted project.

**Mission.** Choose **Link to Mission task** beside the server actions or in the connection menu. Pick the task in Mission. The link stores the server’s display name and opaque profile ID. Opening the link shows the server in Pioneer without connecting or replacing a draft.

**Buran.** Connect to a server, choose **Docker in Buran** and review the endpoint before sharing. The remote account needs the Docker CLI and access to `/var/run/docker.sock`. Pioneer uses the existing SSH connection to list containers and read up to 100 lines of logs. Buran asks before starting, stopping, restarting, pausing or resuming a container. Logs may contain sensitive data. The list is limited to 512 containers and remote output to 160 KiB per command.

Choose **Stop sharing with Buran** to revoke access. Closing either tab or disconnecting also ends sharing. A new SSH session needs fresh approval. Commands that have already reached the remote daemon may still finish. Refresh the list before repeating an interrupted action.

## Disconnect and recover

Disconnecting ends terminals and forwarding. After an unexpected network failure, reconnect to the same saved host to resume an unsaved editor draft in the open tab. Terminal processes, open tunnels and partial transfers are not resumed. Closing the tab or quitting JDE discards in-memory drafts. An abrupt network loss can leave a hidden temporary file on the server.

## Limits and isolation

- One active host per tab. Up to 128 saved servers, 32 recent folders and 24 favorite commands per profile entry. Metrics require permission to execute a fixed shell script on the server.
- Only the host broker reads or creates local project files. Upload and download each require their own grant. Local symlinks, the profile directory and common credential paths such as `.ssh` and `.env` are excluded. The filter cannot identify secrets in arbitrary files. Review folders before uploading.
- Each transfer message carries at most 64 KiB of file data. Listings are bounded at 4,096 local or 2,048 remote entries and also subject to the SDK frame limit. A recursive transfer plan accepts up to 4,096 entries. The remote editor is for individual text files.
- The module has no automatic SSH agent import, remote desktop viewer, reverse tunnel or remote language server. RDP and VNC are separate [roadmap](../../ROADMAP.md) work.

See [verification](VERIFICATION.md) for commands, [the module manifest](module.json) for permissions and [third-party notices](THIRD-PARTY-NOTICES.txt) for the bundled dependencies.
