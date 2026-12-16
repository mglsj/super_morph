// Started by the browser_regressions Rust test against a temporary server.
import { checkActivity } from './activity.mjs';
import assert from 'node:assert/strict';
import { stat } from 'node:fs/promises';
import { chromium } from 'playwright-core';

const [, , baseURL, size] = process.argv;
const width = Number(size);
const browser = await chromium.launch({ executablePath: process.env.BROWSER_EXECUTABLE });
try {
	const page = await browser.newPage({
		baseURL,
		viewport: { width, height: 844 },
		isMobile: width < 768,
		hasTouch: width < 768
	});
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (e) => errors.push(e.message));
	page.on('response', (r) => {
		if (r.status() >= 400 && !(r.status() === 401 && r.url().endsWith('/api/auth/me'))) {
			errors.push(r.status() + ' ' + new URL(r.url()).pathname);
		}
	});
	const button = (name) => page.getByRole('button', { name, exact: true });
	const selector = '/apps/1/profiles/1';
	await page.goto('/login');
	await page.fill('#username', 'tester');
	await page.fill('#password', process.env.UI_TEST_PASSWORD);
	await button('Sign in').click();
	await page.waitForURL(baseURL + '/');

	await checkActivity(page, width);
	for (const path of ['/', '/apps', '/apps/1', '/sources', '/builds', '/builds/1', '/settings', '/downloads', selector]) {
		await page.goto(path);
		await page.waitForFunction(() => document.body.innerText.trim().length > 20);
		await page.evaluate(() => document.fonts.ready);
		if (path === '/apps') {
			const card = page.locator('a[href="/apps/1"]').filter({ hasText: 'Last successful build' });
			await card.getByText(/ v2$/).waitFor();
			await card.getByText('Update available · v3').waitFor();
			if (process.env.UI_SCREENSHOTS) {
				await page.screenshot({ path: process.env.UI_SCREENSHOTS + '/apps-' + width + '.png' });
			}
		}
		if (path === '/') {
			await page.getByRole('table', { name: 'Build history' }).waitFor();
			await page.locator('[data-slot="chart"] svg path:visible').first().waitFor();
			for (const days of [30, 14, 7]) {
				const period = page.getByRole('radio', { name: days + ' days', exact: true });
				await period.click();
				await period.click();
				assert.equal(await period.isChecked(), true);
				await button('Daily totals').click();
				await page.getByText('1 build · 1 succeeded', { exact: true }).waitFor();
				assert.equal(await page.locator('dl dt').count(), days);
				if (days === 30) {
					const header = page.locator('main > header');
					const content = page.locator('[data-slot="page-content"]');
					const original = page.viewportSize();
					const sizes = width < 768 ? [original, { width: 718, height: 768 }] : [original];
					for (const size of sizes) {
						await page.setViewportSize(size);
						await content.evaluate((el) => el.scrollTop = 0);
						const top = (await header.boundingBox()).y;
						assert.ok(top >= 0 && top <= 8);
						await content.evaluate((el) => el.scrollTop = el.scrollHeight);
						assert.ok(await content.evaluate((el) => el.scrollTop > 0));
						assert.equal((await header.boundingBox()).y, top);
						assert.equal(await page.evaluate(() => window.scrollY), 0);
					}
					await page.setViewportSize(original);
					await content.evaluate((el) => el.scrollTop = 0);
				}
				await button('Daily totals').click();
				await page.locator('dl dt').first().waitFor({ state: 'hidden' });
			}
			if (process.env.UI_SCREENSHOTS) {
				await page.screenshot({ path: process.env.UI_SCREENSHOTS + '/dashboard-' + width + '.png', fullPage: true });
			}
		}
		const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
		assert.equal(overflow, 0, path + ' overflow at ' + width + 'px: ' + overflow);
		if (process.env.UI_SCREENSHOTS && path === selector) {
			await page.screenshot({ path: process.env.UI_SCREENSHOTS + '/selector-' + width + '.png', fullPage: true });
		}
	}

	await page.locator('[data-slot="breadcrumb-page"]').filter({ hasText: 'Patches' }).waitFor();
	const patchSearch = page.getByLabel('Search patches', { exact: true });
	await patchSearch.fill('Wildcard');
	await page.getByRole('checkbox', { name: 'Hide ads' }).waitFor({ state: 'hidden' });
	await patchSearch.fill('');
	await button('Options for Wildcard').click();
	const slider = page.getByRole('slider', { name: 'Level' });
	await slider.press('ArrowRight');
	assert.equal(await slider.getAttribute('aria-valuenow'), '3');
	await page.getByRole('radio', { name: 'High' }).click();
	assert.equal(await slider.getAttribute('aria-valuenow'), '8');
	await button('Changed').click();
	assert.equal(await slider.getAttribute('aria-valuenow'), '2');
	await button('Options for Wildcard').click();
	const save = button('Save');
	const banner = page.getByText(/new patch since you last saved/);
	await banner.waitFor();
	await page.getByText('Any version', { exact: true }).first().waitFor();
	assert.equal(await page.getByRole('checkbox', { name: 'Wildcard' }).isChecked(), true);
	assert.equal(await save.isEnabled(), true);
	await save.click();
	await banner.waitFor({ state: 'hidden' });

	// Hold the response until after a second edit. The saved baseline should
	// advance, but All should still be selected and pending when it arrives.
	let release;
	const gate = new Promise((resolve) => { release = resolve; });
	const pattern = '**/api/profiles/1/selection';
	await page.route(pattern, async (route) => {
		const response = await route.fetch();
		await gate;
		await route.fulfill({ response });
	});
	await button('None').click();
	await save.click();
	await button('Saving…').waitFor();
	await button('All').click();
	release();
	await save.waitFor();
	assert.equal(await page.getByRole('checkbox', { checked: true }).count(), 3);
	assert.equal(await save.isEnabled(), true);
	await page.unroute(pattern);
	await save.click();
	await page.locator('button:disabled').filter({ hasText: /^Save$/ }).waitFor();
	await page.reload();
	await page.getByText('3 of 3 selected').waitFor();

	const nav = page.getByRole('navigation', { name: 'Main' });
	const apps = nav.getByRole('link', { name: 'Apps', exact: true });
	if (width < 768) {
		await button('Menu').click();
		await button('Close menu').click();
		await nav.waitFor({ state: 'hidden' });
		await button('Menu').click();
		await nav.waitFor();
		await page.keyboard.press('Escape');
		await nav.waitFor({ state: 'hidden' });
		await button('Menu').click();
	} else {
		await button('Toggle sidebar').click();
		await page.locator('[data-collapsible="icon"]').waitFor();
		await page.reload();
		await page.locator('[data-collapsible="icon"]').waitFor();
		await apps.hover();
		await page.locator('[data-slot="tooltip-content"]').filter({ hasText: 'Apps' }).waitFor();
		await page.keyboard.press('Control+b');
		await page.locator('[data-slot="sidebar"][data-state="expanded"]').waitFor();
	}
	await apps.waitFor();
	assert.equal(await apps.getAttribute('aria-current'), 'page');
	assert.equal(await nav.locator('[data-active]').count(), 1);
	assert.equal(await nav.getByRole('link', { name: 'Public downloads' }).getAttribute('target'), '_blank');
	if (process.env.UI_SCREENSHOTS) {
		await page.locator('[data-sidebar="header"]').getByText('SuperMorph').waitFor();
		await page.evaluate(() => Promise.all(document.getAnimations().filter(a => a.effect.getTiming().iterations !== Infinity).map(a => a.finished.catch(() => {}))));
		await page.screenshot({ path: process.env.UI_SCREENSHOTS + '/sidebar-' + width + '.png' });
	}
	await button('Add app').click();
	const addDialog = page.getByRole('dialog', { name: 'Add app' });
	await addDialog.waitFor();
	const search = addDialog.getByRole('combobox');
	await search.fill('com.example.custom');
	await addDialog.getByRole('option', { name: /Add com.example.custom/ }).waitFor();
	await search.fill('');
	await page.keyboard.press('Escape');
	await addDialog.waitFor({ state: 'hidden' });
	await apps.click();
	if (width < 768) await nav.waitFor({ state: 'hidden' });
	await page.locator('a[href="/apps/1"]').click();
	await button('Remove app').click();
	const confirmation = page.getByRole('alertdialog');
	await confirmation.getByRole('button', { name: 'Cancel' }).click();
	await confirmation.waitFor({ state: 'hidden' });
	await button('New profile').click();
	const copyFrom = page.getByLabel('Start from');
	await copyFrom.selectOption('1');
	assert.equal(await copyFrom.inputValue(), '1');
	await page.keyboard.press('Escape');
	await button('Build').click();
	await page.locator('a[href="/builds/2"]').first().click();
	await page.getByText('Succeeded', { exact: true }).first().waitFor();
	if (width < 768) await button('Menu').click();
	await button('Account menu').click();
	await page.getByRole('menuitem', { name: 'Sign out' }).click();
	await page.waitForURL('**/login');
	await page.goto('/downloads');
	await button('QR').click();
	await page.locator('[role="dialog"] svg[aria-label]').waitFor();
	await page.keyboard.press('Escape');
	const [download] = await Promise.all([
		page.waitForEvent('download'),
		page.getByRole('link', { name: 'Download', exact: true }).click()
	]);
	assert.match(download.suggestedFilename(), /\.apk$/);
	assert.ok((await stat(await download.path())).size > 0);
	assert.deepEqual(errors, []);
	console.log(width + 'px: layout, selection, build, logout, QR and download passed');
} finally {
	await browser.close();
}
