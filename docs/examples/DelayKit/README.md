# Two seconds, one line

A tiny debugging exercise for JDE on Apple silicon. The files work in other editors too. The fictional endpoint exists only on paper. There is no network activity or package installation in the tests.

## Try it

1. Inspect these four files. To use the document inside JDE, open this folder if you trust it. On JDE 0.1.10 choose **Modules → Install Cassini**, review the permissions and install the optional viewer if you agree. JDE downloads the module separately. You can also use any PDF reader.
2. Open `retry.mjs` and `contract.pdf`. In Cassini select **Side by Side**. Focus the PDF and search for `Retry policy` with ⌘F.
3. In the folder, run `node --test checks.mjs` with Node.js 22 or later. Two checks pass. The first one fails on purpose.
4. Fix a single return expression in `retry.mjs`. Run the same command again. All three checks should pass. There is no need to change the tests.
5. If something breaks in JDE, [report the issue](https://github.com/SomeMedic/JDE/issues/new/choose) with your app and macOS versions. Remove private data first.

[Source and setup](https://github.com/SomeMedic/JDE) · [JDE 0.1.10](https://github.com/SomeMedic/JDE/releases/tag/v0.1.10)

This Mac build is ad hoc signed and has no Apple notarization. If your Mac blocks it, leave security settings enabled and see the [installation notes](https://github.com/SomeMedic/JDE/blob/v0.1.10/docs/JDE-beta.md#installation).
