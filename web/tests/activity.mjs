import assert from 'node:assert/strict';

// Only called by disposable test servers. Leave agent access disabled.
export async function checkActivity(page, width) {
	const button = name => page.getByRole('button', {name, exact: true});
	const screenshot = async name => {
		if (process.env.UI_SCREENSHOTS) {
			await page.evaluate(() => Promise.all(document.getAnimations().filter(a => a.effect.getTiming().iterations !== Infinity).map(a => a.finished.catch(() => {}))));
			await page.screenshot({path: process.env.UI_SCREENSHOTS + '/' + name + '-' + width + '.png'});
		}
	};
	const noOverflow = async () => assert.equal(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
	await button('Notifications').click();
	const all = page.getByRole('link', {name: 'View all notifications'});
	await all.waitFor();
	await page.getByText('Signing key needs a backup').first().waitFor();
	await noOverflow();
	await screenshot('notifications');
	await all.click();
	await page.waitForURL('**/notifications');
	await all.waitFor({state: 'hidden'});
	await page.getByRole('tab', {name: 'Needs attention'}).click();
	const search = page.getByLabel('Search notifications');
	await search.fill('Signing key');
	const action = button('Actions for Signing key needs a backup');
	await action.first().click();
	await page.getByRole('menuitem',{name:'Dismiss', exact:true}).click();
	await action.first().waitFor({state:'hidden'});
	await page.getByRole('tab',{name:'Dismissed'}).click();
	await action.first().click();
	await page.getByRole('menuitem',{name:'Restore'}).click();
	await action.first().waitFor({state:'hidden'});
	await page.getByRole('tab',{name:'All',exact:true}).click();
	await action.first().click();
	await page.getByRole('menuitem',{name:'Mark unread'}).click();
	await page.locator('[data-unread]').waitFor();
	await button('Mark all read').click();
	await page.locator('[data-unread]').waitFor({state:'hidden'});
	// An independent API client changes the feed without interacting with
	// the page. Only SSE can cause this browser's badge to update.
	const feed = await (await page.request.get('/api/notifications')).json();
	const key = feed.items.find(n => n.kind === 'key' && !n.resolved_at);
	const mark = await page.request.post('/api/notifications', {
		headers: { 'x-supermorph-csrf': '1' }, data: { action: 'unread', id: key.id }
	});
	assert.equal(mark.status(), 200);
	await page.locator('[data-unread="1"]').waitFor();
	await noOverflow();
	await page.goto('/settings#agents');
	const toggle = page.getByRole('switch',{name:'Enable MCP'});
	await toggle.waitFor();
	assert.equal(await toggle.isChecked(),false);
	await toggle.click();
	await button('Create agent token').click();
	await page.getByLabel('Agent name').fill('UI test ' + width);
	const response = page.waitForResponse(r => r.url().endsWith('/api/agents') && r.request().method() === 'POST');
	await button('Generate token').click();
	const {token} = await (await response).json();
	const call = method => page.request.post('/mcp', {
		headers: { authorization: 'Bearer ' + token },
		data: { jsonrpc: '2.0', id: 1, method, params: {} }
	});
	const listing = await (await call('tools/list')).json();
	assert.ok(listing.result.tools.some(t => t.name === 'get_server_status'));
	assert.ok(!listing.result.tools.some(t => t.name === 'trigger_build'));
	await button('Copy token').waitFor();
	await button('Done').click();
	await page.getByText('UI test ' + width + ' ·', {exact:false}).first().waitFor();
	await noOverflow();
	await button('Revoke').first().click();
	await button('Revoke token').click();
	await button('Revoke').waitFor({state:'hidden'});
	assert.equal((await call('ping')).status(), 401);
	await toggle.click();
	await button('Create agent token').waitFor({state:'hidden'});
	await button('Save preferences').click();
	await page.getByText('Preferences saved').first().waitFor();
	await page.goto('/');
}
