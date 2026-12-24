<?php
use App\Middleware\SecurityHeaders;
use App\Services\Settings;

$company = Settings::get('company_name');
$v = static fn (string $f): string => (string) @filemtime(ROOT_PATH . '/public/' . $f);
?><!doctype html>
<html lang="de">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="robots" content="noindex,nofollow">
  <link rel="icon" type="image/png" href="<?= e(url('assets/icons/icon-192.png')) ?>">
  <title><?= e($title ?? 'Anmelden') ?> · <?= e($company) ?></title>
  <link rel="stylesheet" href="<?= e(url('assets/vendor/boxicons/css/boxicons.min.css')) ?>">
  <link rel="stylesheet" href="<?= e(url('assets/css/app.css')) ?>?v=<?= e($v('assets/css/app.css')) ?>">
  <style nonce="<?= e(SecurityHeaders::nonce()) ?>">:root{--accent: <?= e(Settings::accentRgb()) ?>;}</style>
  <script src="<?= e(url('assets/js/theme.js')) ?>"></script>
  <script src="<?= e(url('assets/js/enhance.js')) ?>?v=<?= e($v('assets/js/enhance.js')) ?>" defer></script>
</head>
<body class="min-h-screen bg-slate-50 text-slate-800 antialiased dark:bg-neutral-950 dark:text-neutral-100">
  <div class="grid min-h-screen lg:grid-cols-[minmax(0,5fr)_minmax(0,6fr)]">
    <aside class="relative hidden overflow-hidden bg-gradient-to-br from-accent to-accent/60 p-12 text-white lg:flex lg:flex-col lg:justify-between" aria-hidden="true">
      <div class="absolute -right-24 -top-24 h-96 w-96 rounded-full bg-white/10"></div>
      <div class="absolute -bottom-32 -left-20 h-[28rem] w-[28rem] rounded-full bg-black/10"></div>
      <div class="relative flex items-center gap-3">
        <?php if (Settings::get('logo_file') !== ''): ?>
          <img src="<?= e(url('branding/logo')) ?>" alt="" class="h-10 w-auto max-w-[160px] rounded-lg bg-white/90 p-1 object-contain">
        <?php else: ?>
          <span class="flex h-10 w-10 items-center justify-center rounded-xl bg-white/20 ring-1 ring-white/30"><i class="bx bxs-chat text-2xl"></i></span>
        <?php endif; ?>
        <span class="text-xl font-semibold tracking-tight"><?= e($company) ?></span>
      </div>
      <div class="relative max-w-md">
        <h2 class="text-4xl font-semibold leading-tight tracking-tight">Zusammenarbeiten, ohne den Überblick zu verlieren.</h2>
        <ul class="mt-8 space-y-4 text-[15px] text-white/90">
          <li class="flex items-start gap-3"><i class="bx bx-lock-alt mt-0.5 text-xl"></i><span>Selbst gehostet: Ihre Nachrichten bleiben auf Ihrem Server.</span></li>
          <li class="flex items-start gap-3"><i class="bx bx-group mt-0.5 text-xl"></i><span>Einzelchats, Gruppen, Threads, Umfragen und Termine.</span></li>
          <li class="flex items-start gap-3"><i class="bx bx-video mt-0.5 text-xl"></i><span>Dateien, Sprachnachrichten und Videomeetings an einem Ort.</span></li>
        </ul>
      </div>
      <p class="relative text-xs text-white/70">Verbindung geschützt per HTTPS</p>
    </aside>
    <main class="flex min-h-screen flex-col justify-center px-5 py-10">
      <div class="mx-auto w-full max-w-[26rem]">
        <div class="mb-8 flex items-center gap-3 lg:hidden">
          <?php if (Settings::get('logo_file') !== ''): ?>
            <img src="<?= e(url('branding/logo')) ?>" alt="" class="h-10 w-auto max-w-[160px] object-contain">
          <?php else: ?>
            <span class="flex h-10 w-10 items-center justify-center rounded-xl bg-accent text-white shadow-soft"><i class="bx bxs-chat text-2xl" aria-hidden="true"></i></span>
          <?php endif; ?>
          <span class="text-xl font-semibold tracking-tight"><?= e($company) ?></span>
        </div>
        <div class="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-soft sm:p-8 dark:border-neutral-800 dark:bg-neutral-900">
          <?= $content ?>
        </div>
        <p class="mt-6 text-center text-xs text-slate-500 dark:text-neutral-500">Nachrichten werden auf dem Server gespeichert · <a class="underline hover:text-accent" href="<?= e(url('privacy')) ?>">Datenschutz</a></p>
      </div>
    </main>
  </div>
</body>
</html>
