<?php
declare(strict_types=1);

namespace App\Controllers\Api;

use App\Core\Controller;
use App\Core\Request;
use App\Core\Response;
use App\Core\HttpException;
use App\Services\Bookmarks;
use App\Services\LinkPreview;
use App\Services\Pins;
use App\Services\RateLimiter;
use App\Services\Reminders;

/** Persönliche Merkhilfen: Merkliste und Erinnerungen an Nachrichten. */
final class ComfortController extends Controller
{
    private function id(Request $r): int
    {
        return (int) ($r->params['id'] ?? 0);
    }

    public function bookmarks(Request $r): Response
    {
        return $this->json(['bookmarks' => Bookmarks::listFor((int) $this->user()['id'])]);
    }

    public function bookmark(Request $r): Response
    {
        Bookmarks::set((int) $this->user()['id'], $this->id($r), true);
        return $this->json(['bookmarked' => true], 201);
    }

    public function unbookmark(Request $r): Response
    {
        Bookmarks::set((int) $this->user()['id'], $this->id($r), false);
        return $this->json(['bookmarked' => false]);
    }

    public function pins(Request $r): Response
    {
        return $this->json(['pins' => Pins::listFor($this->id($r), (int) $this->user()['id'])]);
    }

    public function pin(Request $r): Response
    {
        Pins::set($this->user(), $this->id($r), true);
        return $this->json(['pinned' => true], 201);
    }

    public function unpin(Request $r): Response
    {
        Pins::set($this->user(), $this->id($r), false);
        return $this->json(['pinned' => false]);
    }

    public function linkPreview(Request $r): Response
    {
        if (!LinkPreview::enabled()) {
            return $this->json(['preview' => null]);
        }
        $uid = (string) $this->user()['id'];
        if (!RateLimiter::hit('link_preview', $uid, 40, 60)) {
            throw new HttpException(429, 'Zu viele Vorschau-Abrufe. Bitte warte einen Moment.');
        }
        $p = LinkPreview::get($r->str('url', '', 2000));
        if ($p && $p['image']) {
            $p['image'] = 'api/link-preview/image/' . $p['image'];
        }
        return $this->json(['preview' => $p]);
    }

    public function linkPreviewImage(Request $r): Response
    {
        $path = LinkPreview::imagePath((string) ($r->params['hash'] ?? ''));
        if ($path === null) {
            throw new HttpException(404, 'Nicht gefunden.');
        }
        $mime = (string) (new \finfo(FILEINFO_MIME_TYPE))->file($path);
        if (!in_array($mime, ['image/jpeg', 'image/png', 'image/gif', 'image/webp'], true)) {
            throw new HttpException(404, 'Nicht gefunden.');
        }
        return Response::file($path, ['Content-Type' => $mime, 'Cache-Control' => 'private, max-age=86400', 'X-Content-Type-Options' => 'nosniff', 'Content-Security-Policy' => "default-src 'none'"]);
    }

    public function reminders(Request $r): Response
    {
        return $this->json(['reminders' => Reminders::listFor((int) $this->user()['id'])]);
    }

    public function remind(Request $r): Response
    {
        $res = Reminders::set((int) $this->user()['id'], $this->id($r), $r->str('remind_at', '', 40));
        return $this->json(['reminder' => $res], 201);
    }

    public function unremind(Request $r): Response
    {
        Reminders::cancel((int) $this->user()['id'], $this->id($r));
        return $this->json(['ok' => true]);
    }
}
