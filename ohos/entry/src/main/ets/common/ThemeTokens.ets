/**
 * Theme accent and surface color tokens aligned with the Prism shared theme
 * token ids in `crates/lumina-ui/assets/theme_tokens.tsv`.
 *
 * Accent palettes use exact Prism ARGB values for
 * `accent.<name>.base/solid/solid_hover/soft_bg/border` (including the 0xE6
 * solid alpha and 0x38/0x8C soft/border alpha tokens).
 *
 * Surface page/text values are deliberate OHOS overrides aligned with the
 * base/dark color resources for readable app chrome. `DARK_SURFACE.card` uses
 * the exact Prism `surface.dark.menu_bg` ARGB token (18,18,23,217);
 * `LIGHT_SURFACE.card` is an intentional opaque `#FFFFFF` override because the
 * Prism light HUD menu token is a translucent overlay intended for video HUDs,
 * not page cards.
 */
export interface AccentPalette {
  base: string;
  solid: string;
  solidHover: string;
  softBg: string;
  border: string;
}

export interface SurfacePalette {
  page: string;
  card: string;
  primaryText: string;
  secondaryText: string;
  warningText: string;
  videoBackground: string;
}

export const ACCENT_SKY: AccentPalette = {
  base: '#FF60B1FB',       // accent.sky.base ARGB (96,177,251,255)
  solid: '#E61D79CD',      // accent.sky.solid ARGB (29,121,205,230)
  solidHover: '#FF3190E8', // accent.sky.solid_hover ARGB (49,144,232,255)
  softBg: '#3860B1FB',     // accent.sky.soft_bg ARGB (96,177,251,56)
  border: '#8C60B1FB'      // accent.sky.border ARGB (96,177,251,140)
};

export const ACCENT_VIOLET: AccentPalette = {
  base: '#FFAA6EF7',
  solid: '#E66B22C9',
  solidHover: '#FF8235E3',
  softBg: '#38AA6EF7',
  border: '#8CAA6EF7'
};

export const ACCENT_EMERALD: AccentPalette = {
  base: '#FF4CF0A1',
  solid: '#E627C478',
  solidHover: '#FF3ADE90',
  softBg: '#384CF0A1',
  border: '#8C4CF0A1'
};

export const ACCENT_AMBER: AccentPalette = {
  base: '#FFFBC356',
  solid: '#E6CD911D',
  solidHover: '#FFE8AA31',
  softBg: '#38FBC356',
  border: '#8CFBC356'
};

export const ACCENT_ROSE: AccentPalette = {
  base: '#FFF46C9D',
  solid: '#E6C5265F',
  solidHover: '#FFDF3975',
  softBg: '#38F46C9D',
  border: '#8CF46C9D'
};

export const ACCENT_CORAL: AccentPalette = {
  base: '#FFF7835F',
  solid: '#E6C94A22',
  solidHover: '#FFE35F35',
  softBg: '#38F7835F',
  border: '#8CF7835F'
};

export const DARK_SURFACE: SurfacePalette = {
  page: '#0B1220',
  card: '#D9121217',     // surface.dark.menu_bg exact ARGB (18,18,23,217)
  primaryText: '#F3F4F6',
  secondaryText: '#9CA3AF',
  warningText: '#FBBF24',
  videoBackground: '#000000'
};

export const LIGHT_SURFACE: SurfacePalette = {
  page: '#F8FAFC',
  card: '#FFFFFF',       // deliberate opaque light page card override
  primaryText: '#111827',
  secondaryText: '#6B7280',
  warningText: '#B45309',
  videoBackground: '#000000'
};

export function accentPalette(name: string): AccentPalette {
  if (name === 'violet') {
    return ACCENT_VIOLET;
  }
  if (name === 'emerald') {
    return ACCENT_EMERALD;
  }
  if (name === 'amber') {
    return ACCENT_AMBER;
  }
  if (name === 'rose') {
    return ACCENT_ROSE;
  }
  if (name === 'coral') {
    return ACCENT_CORAL;
  }
  return ACCENT_SKY;
}

export function accentKey(name: string): string {
  if (name === 'violet') {
    return 'AccentViolet';
  }
  if (name === 'emerald') {
    return 'AccentEmerald';
  }
  if (name === 'amber') {
    return 'AccentAmber';
  }
  if (name === 'rose') {
    return 'AccentRose';
  }
  if (name === 'coral') {
    return 'AccentCoral';
  }
  return 'AccentSky';
}

export const ACCENT_NAMES: string[] = ['sky', 'violet', 'emerald', 'amber', 'rose', 'coral'];
