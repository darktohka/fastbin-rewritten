import { ThemeProvider } from "next-themes";
import { Route, Router, Switch } from "wouter";

import { ConfigLoading } from "@/components/common/config-loading";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { CaptchaProvider } from "@/lib/captcha";
import { AppConfigProvider, useAppConfigState } from "@/lib/config";
import { AboutPage } from "@/pages/about";
import { ClonePage } from "@/pages/clone";
import { DeletePage } from "@/pages/delete";
import { HomePage } from "@/pages/home";
import { NotFoundPage } from "@/pages/not-found";
import { SnippetPage } from "@/pages/snippet";

function AppShell() {
  const { config } = useAppConfigState();

  if (!config) {
    return <ConfigLoading />;
  }

  return (
    <CaptchaProvider
      enabled={config.captcha.enabled}
      endpoint={config.captcha.endpoint}
    >
      <Router>
        <Switch>
          <Route component={HomePage} path="/" />
          <Route component={AboutPage} path="/about" />
          <Route component={ClonePage} path="/clone/:key" />
          <Route component={DeletePage} path="/delete/:secret" />
          <Route component={SnippetPage} path="/:key" />
          <Route component={NotFoundPage} />
        </Switch>
      </Router>
      <Toaster />
    </CaptchaProvider>
  );
}

export function App() {
  return (
    <AppConfigProvider>
      <ThemeProvider
        attribute="class"
        defaultTheme="system"
        disableTransitionOnChange
        enableSystem
      >
        <TooltipProvider delayDuration={300}>
          <AppShell />
        </TooltipProvider>
      </ThemeProvider>
    </AppConfigProvider>
  );
}
