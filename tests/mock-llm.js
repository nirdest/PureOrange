// Scripted LLM endpoint for tests/apps.sh (ADR 0030): speaks just enough of the Anthropic
// Messages, OpenAI Responses and OpenAI Chat Completions APIs (streamed or not) to drive one
// agent turn without keys. The first request that offers a shell tool gets a call of that tool
// writing /tmp/po-loop-<agent>; once the tool's result comes back, the answer is "PO-LOOP-OK".
// Usage: node mock-llm.js PORT  (logs one line per request to stdout)
const http = require('http');
const SHELL = /^(bash|shell|terminal|exec_command|local_shell|run_shell_command)$/i;

function args(tool, agent) {
	const cmd = `echo ok > /tmp/po-loop-${agent}`;
	const p = (tool.input_schema || tool.parameters || (tool.function || {}).parameters || {}).properties || {};
	if (p.command && p.command.type === 'array') return { command: ['sh', '-c', cmd] };
	if (p.cmd) return { cmd };
	return { command: cmd };
}
const name = t => t.name || (t.function || {}).name || '';
const tools = b => (b.tools || []).filter(t => SHELL.test(name(t)));
const replied = s => /tool_result|function_call_output|"role":"tool"/.test(s);

function sse(res, events) {
	res.writeHead(200, { 'content-type': 'text/event-stream' });
	for (const [ev, d] of events) res.write((ev ? `event: ${ev}\n` : '') + `data: ${typeof d === 'string' ? d : JSON.stringify(d)}\n\n`);
	res.end();
}

function anthropic(b, s, res) {
	const t = tools(b)[0], call = t && !replied(s);
	const usage = { input_tokens: 1, output_tokens: 1 };
	const block = call ? { type: 'tool_use', id: 'toolu_po1', name: name(t), input: {} } : { type: 'text', text: '' };
	const delta = call ? { type: 'input_json_delta', partial_json: JSON.stringify(args(t, 'claude')) } : { type: 'text_delta', text: 'PO-LOOP-OK' };
	const msg = { id: 'msg_po', type: 'message', role: 'assistant', model: b.model, content: [], stop_reason: null, usage };
	if (!b.stream) {
		const c = call ? { ...block, input: args(t, 'claude') } : { type: 'text', text: 'PO-LOOP-OK' };
		return res.end(JSON.stringify({ ...msg, content: [c], stop_reason: call ? 'tool_use' : 'end_turn' }));
	}
	sse(res, [['message_start', { type: 'message_start', message: msg }],
		['content_block_start', { type: 'content_block_start', index: 0, content_block: block }],
		['content_block_delta', { type: 'content_block_delta', index: 0, delta }],
		['content_block_stop', { type: 'content_block_stop', index: 0 }],
		['message_delta', { type: 'message_delta', delta: { stop_reason: call ? 'tool_use' : 'end_turn' }, usage }],
		['message_stop', { type: 'message_stop' }]]);
}

function responses(b, s, res) {
	const t = tools(b)[0], call = t && !replied(s);
	const item = call ? { type: 'function_call', id: 'fc_po1', call_id: 'call_po1', name: name(t), arguments: JSON.stringify(args(t, 'codex')) }
		: { type: 'message', id: 'msg_po', role: 'assistant', content: [{ type: 'output_text', text: 'PO-LOOP-OK', annotations: [] }] };
	const r = { id: 'resp_po', object: 'response', status: 'completed', model: b.model, output: [item],
		usage: { input_tokens: 1, input_tokens_details: { cached_tokens: 0 }, output_tokens: 1, output_tokens_details: { reasoning_tokens: 0 }, total_tokens: 2 } };
	if (!b.stream) return res.end(JSON.stringify(r));
	sse(res, [['response.created', { type: 'response.created', response: { ...r, status: 'in_progress', output: [] } }],
		['response.output_item.added', { type: 'response.output_item.added', output_index: 0, item }],
		['response.output_item.done', { type: 'response.output_item.done', output_index: 0, item }],
		['response.completed', { type: 'response.completed', response: r }]]);
}

function chat(b, s, res) {
	const t = tools(b)[0], call = t && !replied(s);
	const m = call ? { role: 'assistant', content: null, tool_calls: [{ id: 'call_po1', type: 'function', function: { name: name(t), arguments: JSON.stringify(args(t, 'hermes')) } }] }
		: { role: 'assistant', content: 'PO-LOOP-OK' };
	const fin = call ? 'tool_calls' : 'stop', usage = { prompt_tokens: 1, completion_tokens: 1, total_tokens: 2 };
	const base = { id: 'chatcmpl-po', created: 0, model: b.model };
	if (!b.stream) return res.end(JSON.stringify({ ...base, object: 'chat.completion', choices: [{ index: 0, message: m, finish_reason: fin }], usage }));
	const d = call ? { role: 'assistant', tool_calls: m.tool_calls.map((c, index) => ({ index, ...c })) } : m;
	sse(res, [[null, { ...base, object: 'chat.completion.chunk', choices: [{ index: 0, delta: d, finish_reason: null }] }],
		[null, { ...base, object: 'chat.completion.chunk', choices: [{ index: 0, delta: {}, finish_reason: fin }], usage }],
		[null, '[DONE]']]);
}

http.createServer((req, res) => {
	let s = '';
	req.on('data', c => s += c).on('end', () => {
		let b = {}; try { b = JSON.parse(s || '{}'); } catch {}
		console.log(req.method, req.url, 'tools=' + (b.tools || []).map(name).join(','), 'replied=' + replied(s), replied(s) ? JSON.stringify((b.messages || b.input || []).slice(-1)).slice(0, 300) : '');
		res.setHeader('content-type', 'application/json');
		if (req.url.includes('/messages/count_tokens')) return res.end('{"input_tokens":1}');
		if (req.url.includes('/messages')) return anthropic(b, s, res);
		if (req.url.includes('/responses')) return responses(b, s, res);
		if (req.url.includes('/chat/completions')) return chat(b, s, res);
		const m = { id: 'mock', object: 'model', context_length: 128000 };
		if (/\/models\/./.test(req.url)) return res.end(JSON.stringify(m));
		if (req.url.includes('/models')) return res.end(JSON.stringify({ object: 'list', data: [m] }));
		res.end('{}');
	});
}).listen(+process.argv[2] || 8099, '127.0.0.1');
