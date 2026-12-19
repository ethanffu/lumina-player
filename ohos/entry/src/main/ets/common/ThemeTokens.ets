/**
 * Theme accent and surface color tokens aligned with the Prism shared theme
 * token ids in `crates/lumina-ui/assets/theme_tokens.tsv`.
 *
 * Accent palettes use the exact Prism `accent.<name>.base/solid/solid_hover/
 * soft_bg/border` RGBA values. Surface page/card/text values match the OHOS
 * light/dark resources for System mode and use explicit values for the in-app
 * Dark/Light override.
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
  base: '#60B1FB',       // accent.sky.base
  solid: '#1D79CD',      // accent.sky.solid
  solidHover: '#3190E8', // accent.sky.solid_hover
  softBg: '#3896B1FB',   // accent.sky.soft_bg
  border: '#8C60B1FB'    // accent.sky.border
};

export const ACCENT_VIOLET: AccentPalette = {
  base: '#AA6EF7',
  solid: '#6B22C9',
  solidHover: '#8235E3',
  softBg: '#38AA6EF7',
  border: '#8CAA6EF7'
};

export const ACCENT_EMERALD: AccentPalette = {
  base: '#4CF0A1',
  solid: '#27C478',
  solidHover: '#3ADE90',
  softBg: '#384CF0A1',
  border: '#8C4CF0A1'
};

export const ACCENT_AMBER: AccentPalette = {
  base: '#FBC356',
  solid: '#CD911D',
  solidHover: '#E8AA31',
  softBg: '#38FBC356',
  border: '#8CFBC356'
};

export const ACCENT_ROSE: AccentPalette = {
  base: '#F46C9D',
  solid: '#C5265F',
  solidHover: '#DF3975',
  softBg: '#38F46C9D',
  border: '#8CF46C9D'
};

export const ACCENT_CORAL: AccentPalette = {
  base: '#F7835F',
  solid: '#C94A22',
  solidHover: '#E35F35',
  softBg: '#38F7835F',
  border: '#8CF7835F'
};

export const DARK_SURFACE: SurfacePalette = {
  page: '#0B1220',
  card: '#121217',       // surface.dark.menu_bg (Prism token)
  primaryText: '#F3F4F6',
  secondaryText: '#9CA3AF',
  warningText: '#FBBF24',
  videoBackground: '#000000'
};

export const LIGHT_SURFACE: SurfacePalette = {
  page: '#F8FAFC',
  card: '#FFFFFF',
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
