<?php use App\Core\Csrf; ?>
<div class="text-center">
  <span class="mx-auto mb-4 flex h-12 w-12 items-center justify-center rounded-full bg-accent/10 text-accent"><i class="bx bx-desktop text-3xl" aria-hidden="true"></i></span>
<?php if ($target === null): ?>
  <h1 class="mb-2 text-xl font-semibold tracking-tight">Desktop-App anmelden?</h1>
  <p class="mb-5 text-sm text-slate-500 dark:text-neutral-400">Die App auf <strong>diesem Computer</strong> erhält Zugriff auf das Konto <?= e($user['email']) ?>. Bestätige nur, wenn du die Anmeldung gerade selbst in der App gestartet hast.</p>
  <form method="post" action="<?= e(url('app-login')) ?>">
    <?= Csrf::field() ?>
    <?php foreach ($params as $k => $v): ?><input type="hidden" name="<?= e($k) ?>" value="<?= e((string) $v) ?>"><?php endforeach; ?>
    <button class="btn btn-primary w-full" type="submit">Anmelden</button>
  </form>
  <a class="btn btn-secondary mt-2 w-full" href="<?= e(url('')) ?>">Abbrechen</a>
<?php else: ?>
  <meta http-equiv="refresh" content="0;url=<?= e($target) ?>">
  <h1 class="mb-2 text-xl font-semibold tracking-tight">Zurück zur App</h1>
  <p class="text-sm text-slate-500 dark:text-neutral-400">Die Anmeldung wird übergeben. Du kannst dieses Fenster danach schliessen.</p>
  <a class="btn btn-primary mt-6 w-full" href="<?= e($target) ?>">Weiter</a>
<?php endif; ?>
</div>
