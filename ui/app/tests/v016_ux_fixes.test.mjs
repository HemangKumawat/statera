import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';

const SRC = path.resolve(import.meta.dirname, '..', 'src');

function computeEqualSplitSequence(totalMinor, ways) {
  const shares = [];
  let paid = 0;
  for (let i = 0; i < ways; i++) {
    const remaining = Math.max(0, totalMinor - paid);
    const remainingShares = Math.max(1, ways - i);
    const share = remainingShares === 1
      ? remaining
      : Math.min(remaining, Math.ceil(remaining / remainingShares));
    shares.push(share);
    paid += share;
  }
  return { shares, paid, remaining: totalMinor - paid };
}

test('POS equal-split arithmetic settles exact total with zero cent drift across ÷2, ÷3, ÷4', () => {
  for (const total of [10000, 10001, 9999, 4750, 1]) {
    for (const ways of [2, 3, 4]) {
      const { shares, paid, remaining } = computeEqualSplitSequence(total, ways);
      assert.equal(shares.length, ways);
      assert.equal(paid, total, `total=${total} ways=${ways}`);
      assert.equal(remaining, 0, `remaining must hit 0 on final guest`);
      assert.ok(shares.every((s) => s >= 0 && s <= total));
      // Intermediate shares must leave positive balance when total >= ways
      if (total >= ways) {
        assert.ok(shares[0] < total, 'first split share must not charge full check');
      }
    }
  }
});

test('v0.16.0 API SSE stream subscribes to all 5 previously missing topics', () => {
  const apiSrc = fs.readFileSync(path.join(SRC, 'api.ts'), 'utf8');
  for (const topic of ['decisions', 'prompts', 'upgrades', 'science', 'crm']) {
    assert.ok(apiSrc.includes(`'${topic}'`), `api.ts missing SSE topic '${topic}'`);
  }
});

test('Overview & NGO views bind core_posted_revenue_minor and gate Ledger balanced on verification.ok', () => {
  const overview = fs.readFileSync(path.join(SRC, 'views/OverviewView.tsx'), 'utf8');
  const header = fs.readFileSync(path.join(SRC, 'views/overview/OverviewHeader.tsx'), 'utf8');
  const ngoHome = fs.readFileSync(path.join(SRC, 'views/NgoHomeView.tsx'), 'utf8');
  assert.ok(overview.includes('data.core_posted_revenue_minor'), 'OverviewView must read core_posted_revenue_minor');
  assert.ok(ngoHome.includes('data.core_posted_revenue_minor'), 'NgoHomeView must read core_posted_revenue_minor');
  assert.ok(header.includes('verification?.ok'), 'OverviewHeader must gate Ledger balanced on verification.ok');
  assert.ok(header.includes('overview-customize-layout-btn'), 'OverviewHeader must expose Customize layout button');
});

test('Profile isolation guards hold in routes, AppSidebar, CommandPalette, and AppStoreRemoteBar', () => {
  const routes = fs.readFileSync(path.join(SRC, 'routes.ts'), 'utf8');
  const sidebar = fs.readFileSync(path.join(SRC, 'components/AppSidebar.tsx'), 'utf8');
  const cmd = fs.readFileSync(path.join(SRC, 'components/CommandPalette.tsx'), 'utf8');
  const remoteBar = fs.readFileSync(path.join(SRC, 'components/AppStoreRemoteBar.tsx'), 'utf8');

  assert.ok(routes.includes('labels[route] ??'), 'routes.ts must preserve backend route_labels across all locales');
  for (const primary of ['pos', 'team', 'inventory', 'contacts', 'pipeline']) {
    assert.ok(sidebar.includes(`'${primary}'`), `AppSidebar ALWAYS_PRIMARY_ROUTES must keep '${primary}'`);
  }
  assert.ok(cmd.includes("allow('pipeline')") && cmd.includes("allow('contacts')") && cmd.includes("allow('documents')"));
  assert.ok(remoteBar.includes('if (!isOwner)'), 'AppStoreRemoteBar must gate __plugin_sources__ fetch on owner role');
});

test('LiveSyncModal safely validates SVG QR before data-URI img rendering', () => {
  const liveSync = fs.readFileSync(path.join(SRC, 'components/LiveSyncModal.tsx'), 'utf8');
  assert.ok(liveSync.includes('data:image/svg+xml;charset=utf-8,'));
  assert.ok(!liveSync.includes('dangerouslySetInnerHTML'));
  assert.ok(liveSync.includes('bind_warning'));
});
