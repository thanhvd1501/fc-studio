export const DJ_CONSOLE_ID = 'fc-dj-console'
export const DJ_CONSOLE_OPEN = 'fc-dj-console-open'

// OS-level Tauri drop events are global, even when the modal makes the editor inert.
export const isDjConsoleOpen = () => document.getElementById(DJ_CONSOLE_ID)?.hasAttribute('open') === true
