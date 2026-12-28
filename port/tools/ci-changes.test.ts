import { expect, test } from 'bun:test';
import { join } from 'node:path';

function changes(paths: string[]) {
	const run = Bun.spawnSync(['bash', join(import.meta.dir, 'ci-changes')], { stdin: Buffer.from(paths.map(path => `${path}\n`).join('')) });
	expect(run.exitCode).toBe(0);
	return Object.fromEntries(run.stdout.toString().trim().split('\n').map(line => line.split('=')));
}

test('documents, agent files and README pictures skip the Rust, deps and macOS jobs', () => {
	expect(changes(['README.md', 'AGENTS.md', 'docs/performance.md', 'port/notes.md', 'port/ledger.md', '.agents/skills/pr/SKILL.md', 'port/assets/icon.png', 'port/plans/a.md'])).toEqual({
		rust: 'false',
		deps: 'false',
		macos: 'false',
		nexus: 'false',
	});
});

test('one path outside the docs list runs Rust, while keeping deps and macOS off for portable code', () => {
	for (const path of ['native/crates/app/src/main.rs', 'native/crates/app/src/workbench/walkthrough_part/vs_code_editor_walkthrough.md', 'port/patches/a.md', 'flake.nix', 'new-folder/file']) {
		expect(changes(['README.md', path])).toEqual({ rust: 'true', deps: 'false', macos: 'false', nexus: 'false' });
	}
});

test('dependency and license files trigger deps checks', () => {
	for (const path of ['native/Cargo.lock', 'native/Cargo.toml', 'native/crates/app/Cargo.toml', 'modules/orbit/Cargo.lock', 'modules/relay/Cargo.lock', 'modules/relay/Cargo.toml', 'modules/strata/Cargo.lock', 'modules/strata/Cargo.toml', 'modules/nexus/Cargo.lock', 'modules/nexus/Cargo.toml', 'modules/pioneer/Cargo.lock', 'modules/pioneer/Cargo.toml', 'modules/buran/Cargo.lock', 'modules/buran/Cargo.toml', 'modules/mission/Cargo.lock', 'modules/mission/Cargo.toml', 'modules/horizon/Cargo.lock', 'modules/horizon/Cargo.toml', 'modules/cassini/Cargo.lock', 'modules/cassini/Cargo.toml', 'native/deny.toml', 'port/tools/check-licenses']) {
		expect(changes([path]).deps).toBe('true');
	}
});

test('macOS-specific files and CI workflow changes trigger macOS jobs', () => {
	for (const path of ['native/crates/app/src/webview/macos.rs', 'native/crates/app/src/webview/horizon-probe.js', 'native/vendor/gpui-fast/crates/gpui_platform_apple/src/lib.rs', 'native/crates/app/build.rs', 'port/AppIcon.icon/icon.json', 'port/product.json', '.github/workflows/ci.yml', '.github/workflows/release.yml', 'port/tools/ci-changes']) {
		expect(changes(['README.md', path])).toMatchObject({ rust: 'true', macos: 'true' });
	}
});

test('optional module sources, UI assets and manifests keep the macOS binary checks enabled', () => {
	for (const module of ['orbit', 'relay', 'strata', 'nexus', 'pioneer', 'buran', 'mission', 'horizon', 'cassini']) {
		for (const path of [`port/preview/icons/pebble/${module}.svg`, `modules/${module}/src/main.rs`, `modules/${module}/ui/app.js`, `modules/${module}/ui/style.css`, `modules/${module}/module.json`, `modules/${module}/Cargo.lock`]) {
			expect(changes([path])).toMatchObject({ rust: 'true', macos: 'true' });
		}
	}
});

test('live database checks follow Hubble and its shared inputs only', () => {
	for (const path of ['modules/nexus/src/cache/replace.lua', 'modules/nexus/Cargo.lock', 'modules/nexus/ui/query.test.cjs', 'modules/strata/ui/fonts.css', 'native/crates/jde-module-sdk/src/lib.rs', 'port/preview/icons/pebble/nexus.svg', '.github/workflows/ci.yml', 'port/tools/ci-changes']) {
		expect(changes([path, 'README.md'])).toMatchObject({ rust: 'true', macos: 'true', nexus: 'true' });
	}
	expect(changes(['modules/strata/src/main.rs', 'modules/nexus/README.md', 'modules/pioneer/ui/vendor/LICENSE', 'modules/buran/ui/app.js', 'modules/mission/ui/app.js', 'modules/horizon/ui/app.js', 'modules/cassini/ui/app.js']).nexus).toBe('false');
	expect(changes(['port/tools/module-notices.ts']).macos).toBe('true');
});

test('no path at all runs everything', () => {
	expect(changes([])).toEqual({ rust: 'true', deps: 'true', macos: 'true', nexus: 'true' });
});
