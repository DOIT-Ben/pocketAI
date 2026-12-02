
'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');

const [directory, executablePath] = process.argv.slice(2);
const actions = {
    deepseek: '<button type="button" aria-label="开启新对话">New</button>',
    doubao: '<div data-testid="create_conversation_button">New</div>',
    qianwen: '<button type="button" data-testid="new-chat">New</button>',
    kimi: '<a data-testid="sidebar-new-chat" href="/">New</a>',
};
const clients = [
    ['deepseek', 'https://chat.deepseek.com/', '<textarea id="chat-input"></textarea>'],
    ['doubao', 'https://www.doubao.com/chat/', '<textarea data-testid="chat_input_input"></textarea>'],
    ['qianwen', 'https://www.qianwen.com/', '<div role="textbox" contenteditable="true" data-slate-editor="true"></div>'],
    ['kimi', 'https://www.kimi.com/', '<div role="textbox" contenteditable="true" class="chat-input-editor"></div>'],
];

function script(client, name) {
    return JSON.parse(fs.readFileSync(path.join(directory, 'composer-' + client + '-' + name + '.json'), 'utf8'));
}

async function check(context, [client, origin, editor]) {
    const page = await context.newPage();
    try {
        await page.route('**/*', route => route.request().isNavigationRequest() && route.request().url() === origin
            ? route.fulfill({
                contentType: 'text/html; charset=utf-8',
                body: '<style>[contenteditable]{min-height:40px;white-space:pre-wrap}</style>' +
                    '<main>' + editor + actions[client] + '<button id="send">Send</button></main>' +
                    '<script>let sent=0,newChats=0,image=null;' +
                    'document.querySelector("#send").onclick=()=>sent++;' +
                    'document.querySelector("main").children[1].onclick=e=>{e.preventDefault();newChats++;};' +
                    'document.querySelector("textarea,[role=textbox]").addEventListener("paste",e=>{' +
                    'const file=e.clipboardData.files[0];if(file?.type==="image/png"){e.preventDefault();image={name:file.name,bytes:file.size,type:file.type};}' +
                    '});</script>',
            })
            : route.abort());
        await page.goto(origin);
        const composer = page.locator('textarea,[role=textbox]');
        const run = name => page.evaluate(source => (0, eval)(source), script(client, name));
        const rich = client === 'qianwen' || client === 'kimi';

        await page.evaluate(() => {
            const otherEditor = document.createElement('textarea');
            otherEditor.id = 'unrelated-editor';
            otherEditor.value = '网页上的独立字段';
            document.body.append(otherEditor);
        });
        assert.equal(await run('focus'), 'focused', client + ' can focus the composer beside unrelated editors');
        assert.equal(await composer.first().evaluate(e => document.activeElement === e), true);
        const unrelated = page.locator('#unrelated-editor');
        await unrelated.focus();
        assert.equal(await run('focus'), 'occupied', client + ' respects an already active unrelated editor');
        assert.equal(await unrelated.evaluate(e => document.activeElement === e && e.value === '网页上的独立字段'), true);
        await composer.first().evaluate(e => { e.inert = true; });
        assert.equal(await run('focus'), 'no-editor', client + ' ignores the unavailable composer even beside another editor');
        await composer.first().evaluate(e => { e.inert = false; });
        await unrelated.evaluate(e => { e.blur(); e.remove(); });

        if (client === 'qianwen') {
            await composer.evaluate(e => {
                e.innerHTML = '<div data-slate-node="element"><span data-slate-zero-width="n">\ufeff</span>' +
                    '<span contenteditable="false" data-slate-placeholder="true">请输入</span></div>';
            });
        }
        assert.deepEqual(await run('draft'), { status: 'empty' }, client + ' empty and placeholder');
        assert.equal(await run('translate'), 'ready');
        assert.deepEqual(await run('draft'), { status: 'empty' }, client + ' mode does not fill an empty draft');

        await composer.evaluate((e, isRich) => {
            if (isRich) {
                e.innerHTML = '<div data-slate-node="element"><strong>用户文字</strong></div>' +
                    '<div data-slate-node="element">第二行</div>';
                e.focus();
                const node = e.querySelector('strong').firstChild;
                getSelection().setBaseAndExtent(node, 3, node, 1);
            } else {
                e.value = '用户文字\n第二行';
                e.focus();
                e.setSelectionRange(1, 3, 'backward');
            }
        }, rich);
        const selection = () => composer.evaluate((e, isRich) => isRich
            ? [getSelection().anchorOffset, getSelection().focusOffset]
            : [e.selectionStart, e.selectionEnd, e.selectionDirection], rich);
        const selected = await selection();
        assert.equal(await run('focus'), 'focused', client + ' refocusing an active composer succeeds');
        assert.deepEqual(await selection(), selected, client + ' focusing preserves the backward selection');
        assert.equal(await run('translate'), 'ready', client + ' apply mode');
        assert.match((await run('draft')).text, /^【当前模式：翻译模式】/u);
        assert.equal(await run('explain'), 'ready', client + ' replace owned prefix');
        assert.match((await run('draft')).text, /^【当前模式：解释模式】/u);
        assert.equal(await run('normal'), 'ready', client + ' strip owned prefix');
        assert.deepEqual(await run('draft'), { status: 'text', text: '用户文字\n第二行' });
        if (rich) {
            assert.equal(await composer.locator('strong').textContent(), '用户文字', client + ' keeps rich formatting');
            assert.deepEqual(await page.evaluate(() => [getSelection().anchorOffset, getSelection().focusOffset]), [3, 1]);
        } else {
            assert.deepEqual(await composer.evaluate(e => [e.selectionStart, e.selectionEnd, e.selectionDirection]), [1, 3, 'backward']);
        }

        assert.equal(await run('insert'), 'draft', client + ' protects destination draft');
        assert.deepEqual(await run('draft'), { status: 'text', text: '用户文字\n第二行' });
        await composer.fill('');
        await page.evaluate(() => window.__reflexAttachment = true);
        assert.deepEqual(await run('draft'), { status: 'attachment' });
        assert.equal(await run('insert'), 'draft', client + ' protects attachment-only draft');
        await page.evaluate(() => window.__reflexAttachment = false);
        assert.equal(await run('insert'), 'filled', client + ' stages explicit transfer');
        assert.deepEqual(await run('draft'), { status: 'text', text: '已转入草稿' });
        assert.equal(await run('translate'), 'one-shot', client + ' transfer bypasses duplicate prefix');
        assert.equal(await run('normal'), 'one-shot');
        assert.equal(await run('new'), 'draft', client + ' stops new chat when a draft exists');
        assert.equal(await page.evaluate(() => newChats), 0);
        await composer.fill('原有草稿');
        await composer.evaluate((e, isRich) => {
            e.focus();
            if (isRich) {
                const text = document.createTreeWalker(e, NodeFilter.SHOW_TEXT).nextNode();
                getSelection().setBaseAndExtent(text, 2, text, 1);
            }
            else e.setSelectionRange(1, 2, 'backward');
        }, rich);
        assert.equal(await run('snippet'), 'inserted', client + ' inserts at the selection caret');
        assert.deepEqual(await run('draft'), { status: 'text', text: '原[片段]有草稿' });
        assert.equal(await run('image-watch'), 'ready', client + ' watches the current focused editor');
        assert.equal(await run('image-state'), 'ready', client + ' clipboard has yet to be read');
        assert.equal(await run('image'), 'offered', client + ' offers the selected image to paste handling');
        assert.equal(await run('image-state'), 'offered', client + ' acknowledges an actual image paste event');
        assert.deepEqual(await page.evaluate(() => image), { name: 'Reflex-screenshot.png', bytes: 68, type: 'image/png' });
        assert.equal(await run('new'), 'draft', client + ' stops new chat with a pending draft');
        await composer.fill('');
        assert.equal(await run('new'), 'review-attachments', client + ' asks when attachment state is uncertain');
        await composer.fill('');
        await page.evaluate(() => window.__reflexAttachment = false);
        assert.equal(await run('new'), 'opened');
        assert.equal(await page.evaluate(() => newChats), 1, client + ' invokes only its new-chat action');
        assert.equal(await page.evaluate(() => sent), 0, client + ' no automatic send');
        console.log('PASS ' + client + ': focus, draft, modes, transfer, caret insertion, screenshot and new chat in Chromium');
    } finally {
        await page.close();
    }
}

(async () => {
    const browser = await chromium.launch({ executablePath, headless: true });
    try {
        const context = await browser.newContext({ serviceWorkers: 'block' });
        for (const client of clients) await check(context, client);
    } finally {
        await browser.close();
    }
})().catch(error => { console.error(error); process.exitCode = 1; });
