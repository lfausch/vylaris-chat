<?php
declare(strict_types=1);

namespace App\Services;

/**
 * Darstellung von Release-Notizen (Markdown-Teilmenge) als sicheres HTML: alles wird maskiert, es gibt nur
 * Überschriften, Listen, Tabellen, Zitate, Absätze sowie `code` und **fett**. Keine Links, keine Bilder, kein rohes HTML.
 */
final class ReleaseNotes
{
    /** @param string $skipTitle erste Überschrift mit diesem Text weglassen (z. B. der Tag) */
    public static function render(string $md, string $skipTitle = ''): string
    {
        $lines = preg_split('/\R/', mb_substr($md, 0, 20000)) ?: [];
        $out = '';
        $list = false;
        $para = [];
        $flush = static function () use (&$para, &$out): void {
            if ($para) {
                $out .= '<p class="text-sm leading-relaxed text-slate-600 dark:text-neutral-300">' . Changelog::render(implode(' ', $para)) . '</p>';
                $para = [];
            }
        };
        $closeList = static function () use (&$list, &$out): void {
            if ($list) {
                $out .= '</ul>';
                $list = false;
            }
        };
        for ($i = 0, $n = count($lines); $i < $n; $i++) {
            $t = trim($lines[$i]);
            if ($t === '') {
                $flush();
                $closeList();
                continue;
            }
            if (preg_match('/^(#{1,6})\s+(.+)$/u', $t, $m)) {
                $flush();
                $closeList();
                if ($skipTitle !== '' && trim($m[2]) === $skipTitle) {
                    $skipTitle = '';
                    continue;
                }
                $out .= '<h4 class="mt-4 text-xs font-semibold uppercase tracking-wide text-slate-500 first:mt-0 dark:text-neutral-400">' . Changelog::render($m[2]) . '</h4>';
                continue;
            }
            if (preg_match('/^[*+-]\s+(.+)$/u', $t, $m)) {
                $flush();
                if (!$list) {
                    $out .= '<ul class="my-2 list-disc space-y-1 pl-5 text-sm text-slate-600 dark:text-neutral-300">';
                    $list = true;
                }
                $out .= '<li>' . Changelog::render($m[1]) . '</li>';
                continue;
            }
            if (str_starts_with($t, '>')) {
                $flush();
                $closeList();
                $out .= '<div class="my-3 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-sm text-amber-900 dark:border-amber-900/60 dark:bg-amber-950/40 dark:text-amber-200">' . Changelog::render(ltrim($t, '> ')) . '</div>';
                continue;
            }
            if (str_starts_with($t, '|')) {
                $flush();
                $closeList();
                $rows = [];
                while ($i < $n && str_starts_with(trim($lines[$i]), '|')) {
                    $cells = array_map('trim', explode('|', trim(trim($lines[$i]), '|')));
                    if (!preg_match('/^[\s:|-]+$/', implode('', $cells)) || implode('', $cells) === '') {
                        $rows[] = $cells;
                    }
                    $i++;
                }
                $i--;
                $out .= self::table($rows);
                continue;
            }
            $closeList();
            $para[] = $t;
        }
        $flush();
        $closeList();
        return $out;
    }

    /** @param list<list<string>> $rows */
    private static function table(array $rows): string
    {
        if (!$rows) {
            return '';
        }
        $head = array_shift($rows);
        $emptyHead = trim(implode('', $head)) === '';
        $h = '<div class="my-3 overflow-x-auto rounded-xl border border-slate-200 dark:border-neutral-800"><table class="w-full text-left text-sm">';
        if (!$emptyHead) {
            $h .= '<thead class="bg-slate-50 text-xs uppercase tracking-wide text-slate-500 dark:bg-neutral-800/60 dark:text-neutral-400"><tr>';
            foreach ($head as $c) {
                $h .= '<th class="px-3 py-2 font-semibold">' . Changelog::render($c) . '</th>';
            }
            $h .= '</tr></thead>';
        }
        $h .= '<tbody class="divide-y divide-slate-100 dark:divide-neutral-800">';
        foreach ($rows as $r) {
            $h .= '<tr>';
            foreach ($r as $k => $c) {
                $h .= '<td class="px-3 py-2 ' . ($k === 0 ? 'w-40 font-medium text-slate-500 dark:text-neutral-400' : 'text-slate-700 dark:text-neutral-200') . '">' . Changelog::render($c) . '</td>';
            }
            $h .= '</tr>';
        }
        return $h . '</tbody></table></div>';
    }
}
