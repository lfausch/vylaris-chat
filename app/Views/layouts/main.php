<?php
use App\Core\Csrf;
use App\Middleware\SecurityHeaders;
use App\Services\Settings;

$company = Settings::get('company_name');
$v = static fn (string $f): string => (string) @filemtime(ROOT_PATH . '/public/' . $f);
$privacyOpen = \App\Services\Privacy::openCount();
$wizards = \App\Services\Wizards::all();
$wizItems = [['wizard', 'admin/wizard', 'Alle Assistenten', 'rocket']];
foreach ($wizards as $wk => $wz) {
    $wizItems[] = ['wizard:' . $wk, 'admin/wizard/' . $wk, $wz['title'], $wz['icon']];
}
// Gruppen der Seitenleiste: [Titel, Symbol, Einträge]; Einträge ohne Titel stehen einzeln.
$navGroups = [
    ['', '', [['dashboard', 'admin', 'Übersicht', 'grid-alt']]],
    ['Verwaltung', 'user', [
        ['users', 'admin/users', 'Benutzer', 'user'],
        ['groups', 'admin/groups', 'Gruppen', 'group'],
        ['reports', 'admin/reports', 'Meldungen', 'flag'],
    ]],
    ['Sicherheit & Datenschutz', 'shield-quarter', [
        ['privacy', 'admin/privacy', 'Datenschutz', 'lock-alt'],
        ['security', 'admin/security', 'Sicherheit', 'shield-quarter'],
        ['logs', 'admin/logs', 'Protokoll', 'list-ul'],
    ]],
    ['System', 'cog', [
        ['settings', 'admin/settings', 'Einstellungen', 'cog'],
        ['backup', 'admin/backup', 'Backup', 'archive'],
        ['operations', 'admin/operations', 'Betrieb', 'pulse'],
        ['tests', 'admin/tests', 'Systemtest', 'check-shield'],
    ]],
    ['Funktionen', 'extension', [
        ['meets', 'admin/meets', 'Videokonferenzen', 'video'],
        ['ai', 'admin/ai', 'KI-Assistent', 'bot'],
    ]],
    ['Software', 'package', [
        ['update', 'admin/update', 'Aktualisierung', 'cloud-download'],
        ['changelog', 'admin/changelog', 'Änderungen', 'news'],
    ]],
    ['Assistenten', 'rocket', $wizItems],
];
$activeKey = ($section ?? '') === 'wizard' && ($name ?? '') !== '' ? 'wizard:' . $name : ($section ?? '');
$wizFor = \App\Services\Wizards::FOR_SECTION[$section ?? ''] ?? null;
?><!doctype html>
<html lang="de">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="robots" content="noindex,nofollow">
  <link rel="icon" type="image/png" href="<?= e(url('assets/icons/icon-192.png')) ?>">
  <title><?= e($title ?? 'Administration') ?> · Administration · <?= e($company) ?></title>
  <link rel="stylesheet" href="<?= e(url('assets/vendor/boxicons/css/boxicons.min.css')) ?>">
  <link rel="stylesheet" href="<?= e(url('assets/css/app.css')) ?>?v=<?= e($v('assets/css/app.css')) ?>">
  <style nonce="<?= e(SecurityHeaders::nonce()) ?>">:root{--accent: <?= e(Settings::accentRgb()) ?>;}</style>
  <script src="<?= e(url('assets/js/theme.js')) ?>"></script>
  <script src="<?= e(url('assets/js/enhance.js')) ?>?v=<?= e($v('assets/js/enhance.js')) ?>" defer></script>
  <script src="<?= e(url('assets/js/adminframe.js')) ?>?v=<?= e($v('assets/js/adminframe.js')) ?>"></script>
  <script src="<?= e(url('assets/js/adminnav.js')) ?>" defer></script>
  <script src="<?= e(url('assets/js/adminsearch.js')) ?>" defer></script>
</head>
<body class="min-h-screen bg-slate-100 text-slate-800 antialiased dark:bg-neutral-950 dark:text-neutral-100">
  <a href="#main" class="sr-only focus:not-sr-only focus:absolute focus:left-2 focus:top-2 focus:z-50 focus:rounded-lg focus:bg-white focus:px-3 focus:py-2">Zum Inhalt springen</a>
  <div class="flex min-h-screen flex-col lg:flex-row">
    <aside aria-label="Seitenleiste" class="shrink-0 border-b border-slate-200/80 bg-white lg:sticky lg:top-0 lg:flex lg:h-screen lg:w-64 lg:flex-col lg:overflow-y-auto lg:border-b-0 lg:border-r dark:border-neutral-800 dark:bg-neutral-900">
      <div class="flex items-center gap-2.5 px-5 py-4">
        <?php if (Settings::get('logo_file') !== ''): ?>
          <img src="<?= e(url('branding/logo')) ?>" alt="" class="h-8 w-8 rounded-lg object-contain">
        <?php else: ?>
          <span class="flex h-8 w-8 items-center justify-center rounded-lg bg-accent text-white"><i class="bx bx-shield text-xl" aria-hidden="true"></i></span>
        <?php endif; ?>
        <div class="min-w-0">
          <p class="truncate text-sm font-semibold"><?= e($company) ?></p>
          <p class="text-xs text-slate-500 dark:text-neutral-400">Administration</p>
        </div>
      </div>
      <details class="px-3 pb-3 lg:pb-0" data-admin-menu open>
        <summary class="flex cursor-pointer list-none items-center gap-2 rounded-xl px-3 py-2 text-sm font-medium text-slate-600 lg:hidden dark:text-neutral-300"><i class="bx bx-menu text-xl" aria-hidden="true"></i>Menü</summary>
      <nav aria-label="Administration" class="flex flex-col gap-1" data-admin-nav>
        <?php foreach ($navGroups as [$gTitle, $gIcon, $items]):
          $link = static function (array $it) use ($activeKey, $privacyOpen) {
              [$key, $path, $label, $ic] = $it; $on = $activeKey === $key;
              return '<a href="' . e(url($path)) . '"' . ($on ? ' aria-current="page"' : '') . ' class="flex items-center gap-3 rounded-xl px-3 py-2 text-sm font-medium transition ' . ($on ? 'bg-accent/10 text-accent' : 'text-slate-600 hover:bg-slate-100 dark:text-neutral-300 dark:hover:bg-neutral-800') . '"><i class="bx bx-' . e($ic) . ' text-xl" aria-hidden="true"></i>' . e($label)
                  . ($key === 'privacy' && $privacyOpen > 0 ? '<span class="ml-auto rounded-full bg-accent px-2 py-0.5 text-xs font-semibold text-white" title="Offene Datenschutzanfragen">' . (int) $privacyOpen . '</span>' : '') . '</a>';
          };
          if ($gTitle === '') { foreach ($items as $it) { echo $link($it); } continue; }
          $open = false; $badge = 0;
          foreach ($items as $it) { if ($it[0] === $activeKey || ($it[0] === 'wizard' && ($section ?? '') === 'wizard' && $activeKey === 'wizard')) { $open = true; } if ($it[0] === 'privacy') { $badge = (int) $privacyOpen; } }
          $gid = preg_replace('/[^a-z]/', '', strtolower($gTitle)); ?>
          <details class="group" data-nav-group="<?= e($gid) ?>" <?= $open ? 'open data-active="1"' : '' ?>>
            <summary class="flex cursor-pointer list-none items-center gap-3 rounded-xl px-3 py-2 text-sm font-semibold text-slate-700 hover:bg-slate-100 dark:text-neutral-200 dark:hover:bg-neutral-800">
              <i class="bx bx-<?= e($gIcon) ?> text-xl text-slate-500 dark:text-neutral-400" aria-hidden="true"></i><span><?= e($gTitle) ?></span>
              <?php if ($badge > 0): ?><span class="ml-auto rounded-full bg-accent px-2 py-0.5 text-xs font-semibold text-white" title="Offene Datenschutzanfragen"><?= $badge ?></span><?php endif; ?>
              <i class="bx bx-chevron-down <?= $badge > 0 ? '' : 'ml-auto ' ?>text-lg text-slate-500 dark:text-neutral-400 transition group-open:rotate-180" aria-hidden="true"></i>
            </summary>
            <div class="mt-0.5 flex flex-col gap-0.5 border-l border-slate-200 pl-3 ml-5 dark:border-neutral-700"><?php foreach ($items as $it) { echo $link($it); } ?></div>
          </details>
        <?php endforeach; ?>
      </nav>
      </details>
      <div data-popup="hide" class="hidden border-t border-slate-200 p-3 lg:mt-6 lg:block dark:border-neutral-800">
        <a href="<?= e(url('')) ?>" class="flex items-center gap-3 rounded-xl px-3 py-2.5 text-sm font-medium text-slate-600 hover:bg-slate-100 dark:text-neutral-300 dark:hover:bg-neutral-800"><i class="bx bx-left-arrow-alt text-xl" aria-hidden="true"></i>Zurück zum Messenger</a>
      </div>
      <div class="lg:mt-auto"><?= \App\Services\Watermark::html() ?></div>
    </aside>
    <main id="main" class="mx-auto min-w-0 w-full max-w-[1280px] flex-1 p-4 sm:p-6 lg:p-10">
      <div class="mb-6 flex flex-wrap items-center justify-between gap-3">
        <h1 class="text-2xl font-semibold tracking-tight"><?= e($title ?? '') ?></h1>
        <?php if ($wizFor): ?><a href="<?= e(url('admin/wizard/' . $wizFor)) ?>" class="btn btn-secondary btn-sm ml-auto"><i class="bx bx-rocket text-base" aria-hidden="true"></i>Mit Assistent</a><?php endif; ?>
        <a href="<?= e(url('')) ?>" class="btn btn-secondary btn-sm lg:hidden" data-app="skip" data-popup="hide"><i class="bx bx-left-arrow-alt text-base" aria-hidden="true"></i>Messenger</a>
      </div>
      <?php $clPending = isset($admin['id']) && ($section ?? '') !== 'changelog' ? \App\Services\Changelog::pending((int) $admin['id']) : []; ?>
      <?php if ($clPending): ?>
        <section data-app="skip" class="card mb-4 border-accent/40 p-5" aria-labelledby="h-cl">
          <h2 id="h-cl" class="flex items-center gap-2 text-base font-semibold"><i class="bx bx-gift text-xl text-accent" aria-hidden="true"></i>Neu in Version <?= e(APP_VERSION) ?></h2>
          <?php foreach ($clPending as $cl): ?>
            <div class="mt-3"><h3 class="text-sm font-semibold">Version <?= e($cl['version']) ?><?= $cl['title'] !== '' ? ' – ' . e($cl['title']) : '' ?></h3>
              <ul class="mt-1 list-disc space-y-1 pl-5 text-sm text-slate-600 dark:text-neutral-300"><?php foreach ($cl['items'] as $it): ?><li><?= \App\Services\Changelog::render($it) ?></li><?php endforeach; ?></ul></div>
          <?php endforeach; ?>
          <form method="post" action="<?= e(url('admin/changelog/seen')) ?>" class="mt-4 flex flex-wrap items-center gap-3"><?= \App\Core\Csrf::field() ?><button class="btn btn-primary btn-sm" type="submit">Verstanden</button><a class="text-sm underline" href="<?= e(url('admin/changelog')) ?>">Alle Änderungen</a></form>
        </section>
      <?php endif; ?>
      <?php if (($section ?? '') !== 'update' && \App\Services\Updater::available()): ?>
        <div class="alert alert-info" role="status"><i class="bx bx-cloud-download mt-0.5 text-lg" aria-hidden="true"></i><span class="min-w-0 break-words"><strong>Update verfügbar.</strong> <a class="font-medium underline" href="<?= e(url('admin/update')) ?>">Aktualisierung öffnen</a></span></div>
      <?php endif; ?>
      <?php if (!empty($notice)): ?>
        <div class="alert alert-success" role="status"><i class="bx bx-check-circle mt-0.5 text-lg" aria-hidden="true"></i><span class="min-w-0 break-words"><?= e($notice) ?></span></div>
      <?php endif; ?>
      <?php if (!empty($error)): ?>
        <div class="alert alert-error" role="alert"><i class="bx bx-error-circle mt-0.5 text-lg" aria-hidden="true"></i><span class="min-w-0 break-words"><?= e($error) ?></span></div>
      <?php endif; ?>
      <?= \App\Services\AdminUi::decorate($content) ?>
    </main>
  </div>
</body>
</html>
