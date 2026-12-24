<?php
$icons = [401 => 'log-in', 403 => 'lock-alt', 404 => 'search-alt', 405 => 'block', 413 => 'cloud-upload', 419 => 'time-five', 429 => 'hourglass', 500 => 'error', 503 => 'wrench'];
$hints = [
    403 => 'Wenn du Zugriff brauchst, wende dich an deine Administration.',
    404 => 'Prüfe die Adresse. Vielleicht wurde die Seite verschoben oder der Inhalt gelöscht.',
    419 => 'Lade die vorherige Seite neu und sende das Formular noch einmal ab.',
    429 => 'Warte einen Moment und versuche es dann erneut.',
    500 => 'Versuche es in ein paar Minuten noch einmal. Bleibt der Fehler, informiere deine Administration.',
    503 => 'Die Wartung dauert meist nur wenige Minuten.',
];
?>
<div class="text-center">
  <span class="mx-auto flex h-16 w-16 items-center justify-center rounded-2xl bg-accent/10 text-3xl text-accent"><i class="bx bx-<?= $icons[(int) $status] ?? 'error-circle' ?>" aria-hidden="true"></i></span>
  <p class="mt-4 text-4xl font-semibold tracking-tight text-accent"><?= (int) $status ?></p>
  <h1 class="mt-2 text-xl font-semibold tracking-tight"><?= e($title) ?></h1>
  <p class="mt-2 text-sm text-slate-500 dark:text-neutral-400"><?= e($message) ?></p>
  <?php if (isset($hints[(int) $status])): ?><p class="mt-1 text-sm text-slate-500 dark:text-neutral-400"><?= e($hints[(int) $status]) ?></p><?php endif; ?>
  <div class="mt-6 flex flex-col gap-2">
    <?php if (in_array((int) $status, [429, 500, 503], true)): ?><a class="btn btn-primary w-full" href=""><i class="bx bx-refresh text-base" aria-hidden="true"></i>Erneut versuchen</a><?php endif; ?>
    <a href="<?= e(url('')) ?>" class="btn <?= in_array((int) $status, [429, 500, 503], true) ? 'btn-secondary' : 'btn-primary' ?> w-full"><i class="bx bx-home-alt text-base" aria-hidden="true"></i>Zur Startseite</a>
  </div>
</div>
