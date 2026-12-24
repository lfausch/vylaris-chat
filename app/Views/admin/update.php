<?php use App\Core\Csrf;
use App\Services\Changelog;
use App\Services\ReleaseNotes;

$short = static fn (string $s): string => $s !== '' ? substr($s, 0, 7) : '—';
$ver = static fn (string $tag, string $sha): string => $tag !== '' ? $tag : ($sha !== '' ? substr($sha, 0, 7) : '—');
$when = static fn (int $t): string => $t > 0 ? local_dt(gmdate('Y-m-d H:i:s', $t), 'd.m.Y H:i') : 'noch nie';
$day = static fn (string $iso): string => $iso !== '' && strtotime($iso) ? local_dt(gmdate('Y-m-d H:i:s', (int) strtotime($iso)), 'd.m.Y') : '';
$sz = static fn (int $b): string => $b >= 1048576 ? round($b / 1048576, 1) . ' MB' : max(1, (int) round($b / 1024)) . ' KB';
$ready = $pre['zip'] && $pre['curl'] && $pre['writable'];
$box = 'mt-0.5 h-4 w-4 rounded border-slate-300 text-accent focus:ring-accent';
$isBeta = static fn (string $tag): bool => str_contains($tag, '-beta') || str_contains($tag, '-rc') || str_contains($tag, '-alpha');
$badge = static fn (bool $beta): string => $beta
    ? '<span class="inline-flex items-center gap-1 rounded-full bg-violet-100 px-2 py-0.5 text-[11px] font-semibold text-violet-700 dark:bg-violet-500/15 dark:text-violet-300"><i class="bx bx-test-tube" aria-hidden="true"></i>Beta</span>'
    : '<span class="inline-flex items-center gap-1 rounded-full bg-emerald-100 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300"><i class="bx bx-check-shield" aria-hidden="true"></i>Stable</span>';
$instTag = $st['installed_tag'];
$state = !$st['configured'] ? 'off' : ($st['error'] !== '' ? 'error' : ($st['available'] ? 'new' : ($st['latest'] === '' ? 'unknown' : 'ok')));
$pill = [
    'ok' => ['Aktuell', 'bg-emerald-100 text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300', 'check-circle'],
    'new' => ['Update verfügbar', 'bg-amber-100 text-amber-800 dark:bg-amber-500/15 dark:text-amber-300', 'up-arrow-circle'],
    'error' => ['Prüfung fehlgeschlagen', 'bg-red-100 text-red-700 dark:bg-red-500/15 dark:text-red-300', 'error-circle'],
    'unknown' => ['Noch nicht geprüft', 'bg-slate-100 text-slate-600 dark:bg-neutral-800 dark:text-neutral-300', 'time-five'],
    'off' => ['Nicht eingerichtet', 'bg-slate-100 text-slate-600 dark:bg-neutral-800 dark:text-neutral-300', 'block'],
][$state];
$kv = static fn (string $l, string $v): string => '<div><dt class="text-xs font-medium text-slate-500 dark:text-neutral-400">' . e($l) . '</dt><dd class="mt-0.5 text-sm font-semibold text-slate-800 dark:text-neutral-100">' . $v . '</dd></div>';
$localEntry = null;
foreach (Changelog::entries() as $en) {
    if (version_compare($en['version'], ltrim($instTag !== '' ? $instTag : $version, 'vV'), '<=')) {
        $localEntry = $en;
        break;
    }
}
?>
<div class="space-y-6">
<?php if (!$ready): ?>
  <div class="alert alert-error" role="alert"><i class="bx bx-error-circle mt-0.5 text-lg" aria-hidden="true"></i><span>Voraussetzungen fehlen:
    <?= !$pre['zip'] ? 'PHP-Erweiterung <code>zip</code>. ' : '' ?><?= !$pre['curl'] ? 'PHP-Erweiterung <code>curl</code>. ' : '' ?><?= !$pre['writable'] ? 'Die Code-Verzeichnisse (app, public, database, bin) und storage/cache sind für PHP nicht beschreibbar. ' : '' ?>Das Update kann so nicht installiert werden.</span></div>
<?php endif; ?>
<?php if ($st['configured'] && !$migrated): ?>
  <div class="alert alert-error" role="alert"><i class="bx bx-error-circle mt-0.5 text-lg" aria-hidden="true"></i><span>Die Datenbank-Migrationen sind noch nicht auf dem neuesten Stand. Sie werden bei jedem Seitenaufruf erneut versucht; prüfe das Fehlerprotokoll, falls diese Meldung bleibt.</span></div>
<?php endif; ?>

<section class="card p-5 sm:p-6" aria-labelledby="h-state">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div class="min-w-0">
      <p class="text-xs font-semibold uppercase tracking-wide text-slate-500 dark:text-neutral-400">Installierte Version</p>
      <h2 id="h-state" class="mt-1 flex flex-wrap items-center gap-2.5 text-3xl font-semibold tracking-tight"><?= e($ver($instTag, $st['installed']) !== '—' ? $ver($instTag, $st['installed']) : 'v' . $version) ?> <?= $badge($isBeta($instTag)) ?></h2>
      <p class="mt-2 inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-semibold <?= $pill[1] ?>"><i class="bx bx-<?= $pill[2] ?> text-sm" aria-hidden="true"></i><?= e($pill[0]) ?></p>
    </div>
    <form method="post" action="<?= e(url('admin/update/check')) ?>"><?= Csrf::field() ?><button class="btn btn-secondary" type="submit"><i class="bx bx-refresh text-lg" aria-hidden="true"></i>Jetzt prüfen</button></form>
  </div>
  <dl class="mt-5 grid grid-cols-2 gap-4 border-t border-slate-100 pt-4 dark:border-neutral-800 sm:grid-cols-4">
    <?= $kv('Kanal', $st['update_channel'] === 'beta' ? 'Beta' : 'Stable') ?>
    <?= $kv('Neueste Version', $st['latest'] !== '' ? e($ver($st['tag'], $st['latest'])) : '—') ?>
    <?= $kv('Installiert am', $st['installed_at'] !== '' ? e(local_dt($st['installed_at'], 'd.m.Y H:i')) : '—') ?>
    <?= $kv('Zuletzt geprüft', e($when($st['checked_at']))) ?>
  </dl>
</section>

<?php if ($st['error'] !== ''): ?><div class="alert alert-error" role="alert"><i class="bx bx-error-circle mt-0.5 text-lg" aria-hidden="true"></i><span class="min-w-0 break-words"><?= e($st['error']) ?></span></div><?php endif; ?>

<?php if ($st['configured'] && $st['latest'] !== ''): ?>
<section class="card overflow-hidden" aria-labelledby="h-up">
  <?php if ($st['available']): ?>
  <div class="border-b border-amber-200/70 bg-amber-50/70 px-5 py-4 dark:border-amber-900/40 dark:bg-amber-950/20 sm:px-6">
    <h2 id="h-up" class="flex flex-wrap items-center gap-x-3 gap-y-1 text-base font-semibold">
      <span>Update auf <?= e($ver($st['tag'], $st['latest'])) ?></span> <?= $badge($st['latest_pre'] || $isBeta($st['tag'])) ?>
    </h2>
    <p class="mt-1 flex flex-wrap items-center gap-x-2 text-sm text-slate-600 dark:text-neutral-300">
      <code><?= e($ver($instTag, $st['installed'])) ?></code><i class="bx bx-right-arrow-alt text-lg text-slate-500 dark:text-neutral-400" aria-hidden="true"></i><code><?= e($ver($st['tag'], $st['latest'])) ?></code>
      <?php if ($st['latest_date'] !== ''): ?><span class="text-slate-500 dark:text-neutral-400">·</span><span><?= e($day($st['latest_date'])) ?></span><?php endif; ?>
      <?php if ($st['latest_url'] !== ''): ?><span class="text-slate-500 dark:text-neutral-400">·</span><a class="inline-flex items-center gap-1 text-accent hover:underline" href="<?= e($st['latest_url']) ?>" target="_blank" rel="noopener noreferrer">Auf GitHub ansehen<i class="bx bx-link-external text-sm" aria-hidden="true"></i></a><?php endif; ?>
    </p>
  </div>
  <div class="px-5 py-5 sm:px-6">
    <?php if ($st['latest_body'] !== ''): ?>
      <h3 class="mb-2 text-sm font-semibold">Änderungen</h3>
      <div class="mb-5 max-h-96 overflow-y-auto rounded-xl border border-slate-200 bg-slate-50/60 p-4 dark:border-neutral-800 dark:bg-neutral-950/40"><?= ReleaseNotes::render($st['latest_body'], $st['tag']) ?></div>
    <?php elseif ($st['changes']): ?>
      <ul class="mb-4 list-disc space-y-0.5 pl-5 text-sm text-slate-600 dark:text-neutral-300"><?php foreach ($st['changes'] as $c): ?><li><?= e($c) ?></li><?php endforeach; ?></ul>
    <?php elseif ($st['unknown_base']): ?>
      <p class="mb-4 text-xs text-slate-500 dark:text-neutral-400">Der installierte Stand ist unbekannt (Erstinstallation aus ZIP). Ist die Installation bereits auf dem Stand des Repositories, übernimm ihn mit «Als installiert vermerken»; sonst installiere das Update.</p>
    <?php endif; ?>
    <?php if ($isBeta($st['tag']) || $st['latest_pre']): ?>
      <div class="alert alert-info" role="note"><i class="bx bx-test-tube mt-0.5 text-lg" aria-hidden="true"></i><span>Dies ist eine <strong>Vorabversion</strong>. Sie ist weniger erprobt als ein Stable-Release. Erstelle vor der Installation ein Backup.</span></div>
    <?php endif; ?>
    <form method="post" action="<?= e(url('admin/update/install')) ?>" class="space-y-3">
      <?= Csrf::field() ?>
      <label class="flex items-start gap-2 text-sm"><input type="checkbox" name="backup" value="1" checked class="<?= $box ?>"><span>Vorher ein vollständiges Backup erstellen (Datenbank und Dateien; bei grossen Datenmengen dauert das länger)</span></label>
      <label class="flex items-start gap-2 text-sm"><input type="checkbox" name="confirm" value="1" required class="<?= $box ?>"><span>Ich möchte jetzt aktualisieren. Dabei wird der Messenger für einige Sekunden nicht erreichbar sein.</span></label>
      <div class="flex flex-wrap gap-2"><button class="btn btn-primary" type="submit" <?= $ready ? '' : 'disabled' ?>><i class="bx bx-cloud-download text-lg" aria-hidden="true"></i>Update installieren</button></div>
    </form>
    <?php if ($st['unknown_base']): ?><form method="post" action="<?= e(url('admin/update/baseline')) ?>" class="mt-2"><?= Csrf::field() ?><button class="btn btn-secondary btn-sm" type="submit">Als installiert vermerken (ohne Dateien zu ändern)</button></form><?php endif; ?>
  </div>
  <?php else: ?>
  <div class="flex items-start gap-3 px-5 py-4 sm:px-6">
    <span class="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-emerald-100 text-xl text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300"><i class="bx bx-check" aria-hidden="true"></i></span>
    <div><h2 id="h-up" class="text-base font-semibold">Die Installation ist auf dem neuesten Stand</h2>
      <p class="text-sm text-slate-500 dark:text-neutral-400">Version <?= e($version) ?><?= $st['installed_msg'] !== '' ? ' – ' . e($st['installed_msg']) : '' ?>. Im Kanal «<?= $st['update_channel'] === 'beta' ? 'Beta' : 'Stable' ?>» ist nichts Neueres veröffentlicht.</p>
      <?php if ($st['unknown_base']): ?><form method="post" action="<?= e(url('admin/update/baseline')) ?>" class="mt-2"><?= Csrf::field() ?><button class="btn btn-secondary btn-sm" type="submit">Als installiert vermerken (ohne Dateien zu ändern)</button></form><?php endif; ?></div>
  </div>
  <?php endif; ?>
</section>
<?php endif; ?>

<section class="card p-5 sm:p-6" aria-labelledby="h-hist">
  <h2 id="h-hist" class="mb-1 text-base font-semibold">Versionsverlauf</h2>
  <?php if ($st['releases']): ?>
    <p class="mb-4 text-sm text-slate-500 dark:text-neutral-400">Veröffentlichte Versionen im Kanal «<?= $st['update_channel'] === 'beta' ? 'Beta' : 'Stable' ?>», neueste zuerst.</p>
    <ul class="space-y-2">
    <?php foreach ($st['releases'] as $i => $rel): $isInst = $instTag !== '' && ltrim($instTag, 'vV') === ltrim($rel['tag'], 'vV'); $newer = $instTag !== '' && version_compare(ltrim($rel['tag'], 'vV'), ltrim($instTag, 'vV'), '>'); ?>
      <li><details class="group rounded-xl border border-slate-200 dark:border-neutral-800" <?= $i === 0 ? 'open' : '' ?>>
        <summary class="flex cursor-pointer list-none flex-wrap items-center gap-x-3 gap-y-1 rounded-xl px-4 py-3 hover:bg-slate-50 dark:hover:bg-neutral-800/50">
          <i class="bx bx-chevron-right text-lg text-slate-500 dark:text-neutral-400 group-open:rotate-90" aria-hidden="true"></i>
          <span class="font-semibold"><?= e($rel['tag']) ?></span><?= $badge($rel['pre'] || $isBeta($rel['tag'])) ?>
          <?php if ($isInst): ?><span class="rounded-full bg-accent/10 px-2 py-0.5 text-[11px] font-semibold text-accent">Installiert</span><?php elseif ($newer): ?><span class="rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-semibold text-amber-800 dark:bg-amber-500/15 dark:text-amber-300">Neu</span><?php endif; ?>
          <span class="ml-auto text-xs text-slate-500 dark:text-neutral-400"><?= e($day($rel['date'])) ?></span>
        </summary>
        <div class="border-t border-slate-100 px-4 py-4 dark:border-neutral-800">
          <?= $rel['body'] !== '' ? ReleaseNotes::render($rel['body'], $rel['tag']) : '<p class="text-sm text-slate-500 dark:text-neutral-400">Keine Notizen vorhanden.</p>' ?>
          <?php if ($rel['url'] !== ''): ?><p class="mt-3"><a class="inline-flex items-center gap-1 text-xs text-accent hover:underline" href="<?= e($rel['url']) ?>" target="_blank" rel="noopener noreferrer">Auf GitHub ansehen<i class="bx bx-link-external" aria-hidden="true"></i></a></p><?php endif; ?>
        </div>
      </details></li>
    <?php endforeach; ?>
    </ul>
  <?php else: ?>
    <p class="mb-4 text-sm text-slate-500 dark:text-neutral-400">Sobald eine Prüfung erfolgreich war, erscheinen hier die veröffentlichten Versionen. Bis dahin: die Änderungen der installierten Version.</p>
    <?php if ($localEntry): ?>
      <div class="rounded-xl border border-slate-200 p-4 dark:border-neutral-800"><p class="font-semibold">v<?= e($localEntry['version']) ?><?= $localEntry['title'] !== '' ? ' – ' . e($localEntry['title']) : '' ?></p>
        <ul class="mt-2 list-disc space-y-1 pl-5 text-sm text-slate-600 dark:text-neutral-300"><?php foreach ($localEntry['items'] as $it): ?><li><?= Changelog::render($it) ?></li><?php endforeach; ?></ul></div>
    <?php endif; ?>
  <?php endif; ?>
  <p class="mt-4 text-xs"><a class="text-accent hover:underline" href="<?= e(url('admin/changelog')) ?>">Vollständiges Änderungsprotokoll dieser Installation</a></p>
</section>

<section class="card p-5 sm:p-6" aria-labelledby="h-src">
  <h2 id="h-src" class="mb-1 text-base font-semibold">Update-Kanal und Quelle</h2>
  <p class="mb-4 text-sm text-slate-500 dark:text-neutral-400">Updates kommen aus den veröffentlichten <strong>GitHub-Releases</strong> von <code><?= e($st['repo']) ?></code>; Entwürfe werden immer ignoriert. Der Messenger prüft alle 6 Stunden und zeigt hier und in der Administration einen Hinweis; installiert wird nur auf Klick. <code>config/config.php</code> und <code>storage/</code> bleiben immer unberührt.</p>
  <form method="post" action="<?= e(url('admin/update/channel')) ?>">
    <?= Csrf::field() ?>
    <fieldset class="grid gap-3 sm:grid-cols-2">
      <legend class="label mb-2">Update-Kanal</legend>
      <?php foreach ([['stable', 'Stable', 'check-shield', 'Nur geprüfte, reguläre Releases. Empfohlen für den Betrieb.'], ['beta', 'Beta', 'test-tube', 'Stable-Releases und Vorabversionen. Neue Funktionen früher, dafür weniger erprobt.']] as [$val, $lbl, $ic, $desc]): ?>
        <label class="relative block cursor-pointer">
          <input type="radio" name="channel" value="<?= $val ?>" <?= $st['update_channel'] === $val ? 'checked' : '' ?> class="peer sr-only">
          <span class="flex h-full items-start gap-3 rounded-xl border border-slate-200 p-4 hover:border-slate-300 peer-checked:border-accent peer-checked:bg-accent/5 peer-focus-visible:ring-2 peer-focus-visible:ring-accent peer-checked:[&_i]:text-accent dark:border-neutral-700 dark:hover:border-neutral-600">
            <i class="bx bx-<?= $ic ?> mt-0.5 text-2xl text-slate-500 dark:text-neutral-400" aria-hidden="true"></i>
            <span><span class="block text-sm font-semibold"><?= $lbl ?></span><span class="mt-0.5 block text-xs text-slate-500 dark:text-neutral-400"><?= $desc ?></span></span>
          </span>
        </label>
      <?php endforeach; ?>
    </fieldset>
    <p class="mt-2 text-xs text-slate-500 dark:text-neutral-400">Ein Wechsel installiert nichts. Zurück auf Stable wird keine ältere Version angeboten; dafür dient der Rückbau unten.</p>
    <button class="btn btn-secondary btn-sm mt-3" type="submit">Kanal speichern und prüfen</button>
  </form>
  <div class="alert alert-info mt-5 !mb-0" role="note"><i class="bx bx-info-circle mt-0.5 text-lg" aria-hidden="true"></i><span><strong>Vertrauensgrenze:</strong> Die Echtheit wird nur über HTTPS und den Abgleich des Commits geprüft, nicht über eine Signatur. Wer Schreibzugriff auf das Repository hat, kann damit Code auf dieser Installation ausführen. Schütze das Repository entsprechend (Zwei-Faktor, Branch-Schutz).</span></div>
</section>

<?php if ($backups): ?>
<section class="card p-5 sm:p-6" aria-labelledby="h-rb">
  <h2 id="h-rb" class="mb-1 text-base font-semibold">Rückbau</h2>
  <p class="mb-3 text-sm text-slate-500 dark:text-neutral-400">Vor jedem Update wird der bisherige Code gesichert (die letzten 3 bleiben). Ein Rückbau stellt <strong>nur den Code</strong> wieder her, nicht die Datenbank; Migrationen sind in der Regel nur ergänzend und mit älterem Code verträglich. Für einen vollständigen Rückbau dient das Backup.</p>
  <ul class="mb-3 space-y-1 text-sm text-slate-600 dark:text-neutral-300"><?php foreach ($backups as $b): ?><li><code><?= e($b['file']) ?></code> · <?= e($sz($b['size'])) ?> · <?= e(local_dt(gmdate('Y-m-d H:i:s', $b['at']), 'd.m.Y H:i')) ?></li><?php endforeach; ?></ul>
  <form method="post" action="<?= e(url('admin/update/rollback')) ?>" class="flex flex-wrap items-center gap-3"><?= Csrf::field() ?>
    <label class="flex items-center gap-2 text-sm"><input type="checkbox" name="confirm" value="1" required class="<?= $box ?>"><span>Ja, den Code auf die jüngste Sicherung zurücksetzen</span></label>
    <button class="btn btn-secondary" type="submit">Code zurücksetzen</button></form>
</section>
<?php endif; ?>
</div>
