/**
 * Cards without the ray tracing the game's lighting needs (DXR 1.1), by the name Windows gives them. Only names that are sure:
 * "AMD Radeon(TM) Graphics", say, is both a processor's old Vega and its new RDNA 2.
 */
const without = /\b(?:GTX|GT|MX) ?\d{3}|\bQuadro [KMPT]\d|\bRX ?(?:[45]\d{2}|5\d{3})(?!\d)|\bVega\b|\bR[579]\b|\b(?:UHD|HD|Iris)\b/i

export const cannotRun = (gpu: string | null | undefined): boolean => without.test(gpu ?? '')
