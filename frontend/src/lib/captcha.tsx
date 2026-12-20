import { useCaptcha } from "pow-captcha-react";
import { createContext, type ReactNode, useContext, useMemo } from "react";

export interface CaptchaController {
  /** Whether the backend has captcha enforcement enabled. */
  enabled: boolean;
  /** A token is available and no solve/error is in progress. */
  ready: boolean;
  solving: boolean;
  progress: number | null;
  error: string | null;
  /** Consumes (and resets) the current single-use token. */
  takeToken: () => string | null;
  reset: () => void;
}

const disabledController: CaptchaController = {
  enabled: false,
  ready: true,
  solving: false,
  progress: null,
  error: null,
  takeToken: () => null,
  reset: () => {
    // Nothing to reset when captcha is disabled.
  },
};

const CaptchaContext = createContext<CaptchaController>(disabledController);

function EnabledCaptchaProvider({
  endpoint,
  children,
}: {
  endpoint: string;
  children: ReactNode;
}) {
  // This hook auto-solves on mount, so it must never run when captcha is off.
  const {
    captchaToken,
    solvingCaptcha,
    captchaError,
    captchaProgress,
    resetCaptcha,
    consumeCaptchaToken,
  } = useCaptcha({ endpoint });

  const value = useMemo<CaptchaController>(
    () => ({
      enabled: true,
      ready: Boolean(captchaToken) && !solvingCaptcha && !captchaError,
      solving: solvingCaptcha,
      progress: captchaProgress,
      error: solvingCaptcha ? null : captchaError,
      takeToken: () => consumeCaptchaToken(),
      reset: () => resetCaptcha(),
    }),
    [
      captchaToken,
      solvingCaptcha,
      captchaError,
      captchaProgress,
      consumeCaptchaToken,
      resetCaptcha,
    ],
  );

  return (
    <CaptchaContext.Provider value={value}>{children}</CaptchaContext.Provider>
  );
}

export function CaptchaProvider({
  enabled,
  endpoint,
  children,
}: {
  enabled: boolean;
  endpoint: string;
  children: ReactNode;
}) {
  if (enabled) {
    return (
      <EnabledCaptchaProvider endpoint={endpoint}>
        {children}
      </EnabledCaptchaProvider>
    );
  }

  return (
    <CaptchaContext.Provider value={disabledController}>
      {children}
    </CaptchaContext.Provider>
  );
}

export function useCaptchaController(): CaptchaController {
  return useContext(CaptchaContext);
}
