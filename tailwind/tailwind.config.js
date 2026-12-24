/** Tailwind-Konfiguration. Build: npm install && npm run build */
module.exports = {
  // hover:/group-hover: gelten nur auf Geräten mit echtem Hover. Sonst löst auf iOS/Android der erste Tipp nur den «Hover» aus
  // und erst der zweite die Aktion (klebriger Hover).
  future: { hoverOnlyWhenSupported: true },
  darkMode: 'class',
  content: [
    '../app/Views/**/*.php',
    '../app/Services/ReleaseNotes.php',
    '../public/assets/js/**/*.js',
    '../public/setup.php',
  ],
  theme: {
    extend: {
      colors: {
        // Akzentfarbe ist im Adminbereich frei konfigurierbar (CSS-Variable --accent als "r g b")
        accent: 'rgb(var(--accent) / <alpha-value>)',
        // Ruhigere, leicht bläuliche Neutraltöne (hell: slate, dunkel: neutral)
        slate: { 50: '#f6f7fa', 100: '#eef1f5', 200: '#e2e6ed', 300: '#cdd3dd', 400: '#9aa3b2', 500: '#616b7f', 600: '#4a5468', 700: '#353d4e', 800: '#1e2533', 900: '#121826', 950: '#0b101b' },
        neutral: { 50: '#f7f8fa', 100: '#eceef2', 200: '#dde1e8', 300: '#c3c9d4', 400: '#949cab', 500: '#6b7384', 600: '#4f5767', 700: '#323946', 800: '#1f2530', 900: '#161b24', 950: '#0d1118' },
      },
      fontFamily: {
        sans: ['ui-sans-serif', 'system-ui', '-apple-system', 'Segoe UI', 'Roboto', 'Helvetica Neue', 'Arial', 'Noto Sans', 'sans-serif'],
      },
      boxShadow: {
        soft: '0 1px 2px rgba(16,24,40,.04), 0 4px 16px -6px rgba(16,24,40,.10)',
        pop: '0 16px 48px -12px rgba(16,24,40,.30), 0 2px 6px rgba(16,24,40,.06)',
        bubble: '0 1px 1px rgba(16,24,40,.05)',
      },
      keyframes: {
        fadeIn: { from: { opacity: '0' }, to: { opacity: '1' } },
        slideUp: { from: { opacity: '0', transform: 'translateY(8px)' }, to: { opacity: '1', transform: 'translateY(0)' } },
        popIn: { from: { opacity: '0', transform: 'scale(.97)' }, to: { opacity: '1', transform: 'scale(1)' } },
        slideLeft: { from: { transform: 'translateX(100%)' }, to: { transform: 'translateX(0)' } },
      },
      animation: {
        'fade-in': 'fadeIn .15s ease-out',
        'slide-up': 'slideUp .2s ease-out',
        'pop-in': 'popIn .15s ease-out',
        'slide-left': 'slideLeft .2s ease-out',
      },
    },
  },
  plugins: [],
};
