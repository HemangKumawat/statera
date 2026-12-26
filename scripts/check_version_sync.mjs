#!/usr/bin/env node
/**
 * Automated Version & Repository Drift Guard for Statera.
 *
 * Reads the canonical workspace version and GitHub owner/repo slug from Cargo.toml
 * and verifies that every container, app store, package manager, installer, and
 * public metadata manifest stays in lockstep with zero stale org references.
 */
import fs from 'node:fs';
import path from 'node:path';

const REPO_ROOT = path.resolve(import.meta.dirname, '..');
const DEAD_ORG_RE = /\bstatera-os\b/i;

function readText(rel) {
  const full = path.join(REPO_ROOT, rel);
  if (!fs.existsSync(full)) return null;
  return fs.readFileSync(full, 'utf8');
}

function readCargoCanonical() {
  const cargo = readText('Cargo.toml');
  if (!cargo) {
    throw new Error('Cargo.toml not found at repository root');
  }
  const pkgMatch = cargo.match(/\[workspace\.package\]([\s\S]*?)(?:\n\[|$)/);
  const block = pkgMatch ? pkgMatch[1] : cargo;
  const verMatch = block.match(/^\s*version\s*=\s*"([^"]+)"/m);
  const repoMatch = block.match(/^\s*repository\s*=\s*"https:\/\/github\.com\/([^/"\s]+\/[^/"\s]+)\/?\"/m);
  if (!verMatch) throw new Error('Could not parse [workspace.package].version from Cargo.toml');
  if (!repoMatch) throw new Error('Could not parse [workspace.package].repository GitHub slug from Cargo.toml');
  return {
    version: verMatch[1].trim(),
    repoSlug: repoMatch[1].trim(),
  };
}

function listFiles(relPaths) {
  const out = [];
  for (const rel of relPaths) {
    const full = path.join(REPO_ROOT, rel);
    if (!fs.existsSync(full)) {
      out.push({ rel, missing: true });
      continue;
    }
    const stat = fs.statSync(full);
    if (stat.isDirectory()) {
      for (const entry of fs.readdirSync(full, { withFileTypes: true })) {
        const childRel = path.posix.join(rel, entry.name);
        if (entry.isDirectory()) {
          out.push(...listFiles([childRel]));
        } else {
          out.push({ rel: childRel, missing: false });
        }
      }
    } else {
      out.push({ rel, missing: false });
    }
  }
  return out;
}

function main() {
  const { version, repoSlug } = readCargoCanonical();
  const repoSlugLc = repoSlug.toLowerCase();
  const expectedImage = `ghcr.io/${repoSlugLc}:${version}`;
  const expectedGithubUrl = `https://github.com/${repoSlug}`;

  const findings = [];

  if (DEAD_ORG_RE.test(repoSlug)) {
    findings.push(`Cargo.toml: repository still references retired org '${repoSlug}'`);
  }

  const checkImage = (rel, text, label = 'GHCR image') => {
    const matches = [...text.matchAll(/ghcr\.io\/([a-z0-9_.-]+\/[a-z0-9_.-]+):([0-9]+\.[0-9]+\.[0-9]+(?:-[a-z0-9.]+)?)/gi)];
    if (matches.length === 0) {
      findings.push(`${rel}: missing pinned ${label} (${expectedImage})`);
      return;
    }
    for (const m of matches) {
      const actual = `ghcr.io/${m[1].toLowerCase()}:${m[2]}`;
      if (actual !== expectedImage) {
        findings.push(`${rel}: ${label} is '${m[0]}', expected '${expectedImage}'`);
      }
    }
  };

  const checkPattern = (rel, text, re, label, expectedDisplay) => {
    const m = text.match(re);
    if (!m) {
      findings.push(`${rel}: missing ${label} (expected '${expectedDisplay}')`);
      return;
    }
    if (m[1] !== expectedDisplay) {
      findings.push(`${rel}: ${label} is '${m[1]}', expected '${expectedDisplay}'`);
    }
  };

  const trackedTargets = [
    'Dockerfile',
    'ui/app/package.json',
    'deploy/once/compose.yml',
    'deploy/modc/statera',
    'deploy/omarchy/statera.container',
    'deploy/omarchy/statera.pkg.toml',
    'deploy/omarchy/install.sh',
    'deploy/dokploy/statera',
    'deploy/umbrel',
    'deploy/casaos/Apps/Statera/docker-compose.yml',
    'deploy/runtipi/apps/statera',
    'deploy/coolify/docker-compose.yaml',
    'deploy/docker-compose.tailscale.yml',
    'deploy/sandbox/docker-compose.yml',
    'docker-compose.yml',
    'install.sh',
    'flake.nix',
    'publiccode.yml',
    'packaging/aur/PKGBUILD',
    'packaging/homebrew/statera.rb.tmpl',
    '.github/ISSUE_TEMPLATE/config.yml',
    '.github/workflows/release-container.yml',
  ];

  // 1. Existence & zero retired-org scan across all tracked targets
  const expanded = listFiles(trackedTargets);
  for (const item of expanded) {
    if (item.missing) {
      findings.push(`${item.rel}: expected manifest file is missing`);
      continue;
    }
    if (item.rel.endsWith('.svg') || item.rel.endsWith('.png')) continue;
    const text = readText(item.rel);
    if (text && DEAD_ORG_RE.test(text)) {
      const lines = text.split('\n');
      lines.forEach((line, idx) => {
        if (DEAD_ORG_RE.test(line)) {
          findings.push(`${item.rel}:${idx + 1}: references retired org 'statera-os'`);
        }
      });
    }
  }

  // 2. Exact version & image/repo pin checks
  const df = readText('Dockerfile');
  if (df) {
    const argVers = [...df.matchAll(/^ARG\s+STATERA_VERSION=([^\s]+)$/gm)];
    if (argVers.length < 2) {
      findings.push(`Dockerfile: expected >=2 'ARG STATERA_VERSION=${version}' declarations`);
    }
    for (const m of argVers) {
      if (m[1] !== version) findings.push(`Dockerfile: ARG STATERA_VERSION=${m[1]}, expected ${version}`);
    }
    checkPattern('Dockerfile', df, /^ARG\s+STATERA_RELEASE_REPO=([^\s]+)$/m, 'ARG STATERA_RELEASE_REPO', repoSlug);
    checkPattern('Dockerfile', df, /org\.opencontainers\.image\.source="([^"]+)"/, 'OCI source label', expectedGithubUrl);
    checkPattern('Dockerfile', df, /org\.opencontainers\.image\.url="([^"]+)"/, 'OCI url label', expectedGithubUrl);
  }

  const uiPkg = readText('ui/app/package.json');
  if (uiPkg) {
    const parsed = JSON.parse(uiPkg);
    if (parsed.version !== version) {
      findings.push(`ui/app/package.json: version is '${parsed.version}', expected '${version}'`);
    }
  }

  for (const rel of [
    'docker-compose.yml',
    'deploy/once/compose.yml',
    'deploy/modc/statera/docker-compose.yml',
    'deploy/omarchy/statera.container',
    'deploy/dokploy/statera/docker-compose.yml',
    'deploy/umbrel/statera-erp/docker-compose.yml',
    'deploy/casaos/Apps/Statera/docker-compose.yml',
    'deploy/runtipi/apps/statera/docker-compose.yml',
    'deploy/coolify/docker-compose.yaml',
    'deploy/sandbox/docker-compose.yml',
  ]) {
    const text = readText(rel);
    if (text) checkImage(rel, text);
  }

  const omarchyApp = readText('deploy/modc/statera/omarchy-app.yml');
  if (omarchyApp) {
    checkPattern('deploy/modc/statera/omarchy-app.yml', omarchyApp, /^version:\s*"([^"]+)"/m, 'version', version);
    checkPattern('deploy/modc/statera/omarchy-app.yml', omarchyApp, /^repo:\s*(\S+)/m, 'repo', expectedGithubUrl);
  }

  const omarchyPkg = readText('deploy/omarchy/statera.pkg.toml');
  if (omarchyPkg) {
    checkPattern('deploy/omarchy/statera.pkg.toml', omarchyPkg, /^version\s*=\s*"([^"]+)"/m, 'version', version);
  }

  const dokployMeta = readText('deploy/dokploy/statera/meta.json');
  if (dokployMeta) {
    const parsed = JSON.parse(dokployMeta);
    if (parsed.version !== version) {
      findings.push(`deploy/dokploy/statera/meta.json: version is '${parsed.version}', expected '${version}'`);
    }
    if (parsed.links?.github !== expectedGithubUrl) {
      findings.push(`deploy/dokploy/statera/meta.json: links.github is '${parsed.links?.github}', expected '${expectedGithubUrl}'`);
    }
  }

  const umbrelApp = readText('deploy/umbrel/statera-erp/umbrel-app.yml');
  if (umbrelApp) {
    checkPattern('deploy/umbrel/statera-erp/umbrel-app.yml', umbrelApp, /^version:\s*"([^"]+)"/m, 'version', version);
    checkPattern('deploy/umbrel/statera-erp/umbrel-app.yml', umbrelApp, /^repo:\s*(\S+)/m, 'repo', expectedGithubUrl);
  }

  const casaos = readText('deploy/casaos/Apps/Statera/docker-compose.yml');
  if (casaos) {
    checkPattern('deploy/casaos/Apps/Statera/docker-compose.yml', casaos, /^\s*version:\s*"([^"]+)"/m, 'x-casaos.version', version);
    checkPattern('deploy/casaos/Apps/Statera/docker-compose.yml', casaos, /^\s*repo:\s*"?([^"\s]+)"?/m, 'x-casaos.repo', expectedGithubUrl);
  }

  const runtipiCfg = readText('deploy/runtipi/apps/statera/config.json');
  if (runtipiCfg) {
    const parsed = JSON.parse(runtipiCfg);
    if (parsed.version !== version) {
      findings.push(`deploy/runtipi/apps/statera/config.json: version is '${parsed.version}', expected '${version}'`);
    }
    if (parsed.source !== expectedGithubUrl) {
      findings.push(`deploy/runtipi/apps/statera/config.json: source is '${parsed.source}', expected '${expectedGithubUrl}'`);
    }
  }

  const publiccode = readText('publiccode.yml');
  if (publiccode) {
    checkPattern('publiccode.yml', publiccode, /^softwareVersion:\s*"([^"]+)"/m, 'softwareVersion', version);
    checkPattern('publiccode.yml', publiccode, /^url:\s*"?([^"\s]+)"?/m, 'url', expectedGithubUrl);
  }

  const pkgbuild = readText('packaging/aur/PKGBUILD');
  if (pkgbuild) {
    checkPattern('packaging/aur/PKGBUILD', pkgbuild, /^pkgver=([^\s]+)$/m, 'pkgver', version);
    checkPattern('packaging/aur/PKGBUILD', pkgbuild, /^url="([^"]+)"$/m, 'url', expectedGithubUrl);
  }

  const flake = readText('flake.nix');
  if (flake) {
    checkPattern('flake.nix', flake, /^\s*version\s*=\s*"([^"]+)";/m, 'version', version);
  }

  const omarchyInstall = readText('deploy/omarchy/install.sh');
  if (omarchyInstall) {
    checkPattern('deploy/omarchy/install.sh', omarchyInstall, /STATERA_VERSION="\$\{STATERA_VERSION:-([^}]+)\}"/, 'default STATERA_VERSION', version);
    checkPattern('deploy/omarchy/install.sh', omarchyInstall, /STATERA_REPO="\$\{STATERA_REPO:-([^}]+)\}"/, 'default STATERA_REPO', repoSlug);
  }

  const releaseWf = readText('.github/workflows/release-container.yml');
  if (releaseWf) {
    checkPattern('.github/workflows/release-container.yml', releaseWf, /^\s*default:\s*"([^"]+)"/m, 'workflow_dispatch default tag', version);
  }

  if (findings.length > 0) {
    console.error(`VERSION & REPO SYNC CHECK FAILED (canonical ${version} · ${repoSlug} · ${findings.length} issue(s)):`);
    for (const f of findings) console.error(`  - ${f}`);
    process.exit(1);
  }

  console.log(`VERSION & REPO SYNC CHECK PASS: ${version} · ${repoSlug} (${expectedImage}) verified across ${expanded.length} manifests.`);
}

main();
