// After port/tools/build-exthost, use the upstream decorator settings:
// bun test --tsconfig-override out-exthost/build/src/tsconfig.base.json port/patches/ipc.net.test.ts
import { expect, test } from 'bun:test';
import { VSBuffer } from '../../out-exthost/build/src/vs/base/common/buffer.ts';
import { Emitter, Event } from '../../out-exthost/build/src/vs/base/common/event.ts';
import { PersistentProtocol } from '../../out-exthost/build/src/vs/base/parts/ipc/common/ipc.net.ts';

function pair() {
	const incoming = new Emitter<VSBuffer>();
	const outgoing = new Emitter<VSBuffer>();
	const endpoint = (read: Emitter<VSBuffer>, write: Emitter<VSBuffer>) => new PersistentProtocol({
		socket: {
			onData: read.event, onClose: Event.None, onEnd: Event.None,
			write: data => write.fire(data), traceSocketEvent() {}, end() {}, dispose() {}, async drain() {},
		},
		loadEstimator: { hasHighLoad: () => false },
		sendKeepAlive: false,
	});
	const host = endpoint(incoming, outgoing);
	const app = endpoint(outgoing, incoming);
	const received: string[] = [];
	const writes: number[] = [];
	outgoing.event(chunk => writes.push(chunk.byteLength));
	app.onMessage(data => received.push(data.toString()));
	return { host, app, received, writes, dispose() {
		host.dispose();
		app.dispose();
		incoming.dispose();
		outgoing.dispose();
	} };
}

test('host batches synchronous RPC frames in order before the next timer', async () => {
	const p = pair();
	try {
		p.host.send(VSBuffer.fromString('request'));
		p.host.send(VSBuffer.fromString('cancel'));
		expect(p.received).toEqual([]);
		await Promise.resolve();
		expect(p.received).toEqual(['request', 'cancel']);
		expect(p.writes).toHaveLength(1);
	} finally {
		p.dispose();
	}
});

test('paused writes wait for resume, explicit flush does not duplicate pending frames', async () => {
	const p = pair();
	try {
		p.host.pauseSocketWriting();
		p.host.send(VSBuffer.fromString('first'));
		await Promise.resolve();
		expect(p.writes).toHaveLength(0);
		p.app.sendResume();
		p.app.flush();
		await Promise.resolve();
		expect(p.received).toEqual(['first']);
		p.host.send(VSBuffer.fromString('second'));
		p.host.flush();
		expect(p.received).toEqual(['first', 'second']);
		await Promise.resolve();
		expect(p.writes).toHaveLength(2);
	} finally {
		p.dispose();
	}
});
