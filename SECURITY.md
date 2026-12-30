# JDE Security Policy

## Reporting a vulnerability

Use [GitHub’s private vulnerability reporting form](https://github.com/SomeMedic/JDE/security/advisories/new) to contact the JDE maintainer, [@SomeMedic](https://github.com/SomeMedic). Keep vulnerability reports out of issues, pull requests and discussions.

Please include the following information when available.

- The JDE version shown in About JDE, the affected module and its version if applicable, the build commit if known, your operating system and CPU architecture.
- The impact and the conditions needed to trigger the problem, such as opening a workspace or activating an extension.
- Steps to reproduce the problem using a minimal example with synthetic data.
- Relevant log or crash report excerpts with tokens, personal information, private paths and project content removed.

For a [cross-module action](docs/modules.md#work-across-modules), include both module versions, the direction of the action, the project trust state and the permissions you approved. Replace private URLs, request data, server names and credentials with synthetic examples.

## Builds and fixes

JDE distributes macOS builds through [GitHub Releases](https://github.com/SomeMedic/JDE/releases). Automatic updates are disabled. Include the affected build in your report even if you have not tested the latest `master`. To verify a fix, use a trusted build containing the corrected commit and follow the [JDE verification instructions](docs/JDE.md#how-to-reproduce).

## Scope

Report issues in JDE's Rust code, build tools, [Code-OSS patches](port/patches), packaged application, optional JDE modules, update mechanism and extension host integration to the JDE maintainer.

If the problem originates in Visual Studio Code, follow [Microsoft's security policy](https://github.com/microsoft/vscode/security/policy). For a vulnerability in a third-party extension, contact its publisher privately. If the source is unclear or JDE users are affected, let the JDE maintainer know.
