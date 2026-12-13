import { isDevMode } from '@angular/core';
import { Routes } from '@angular/router';
import { guestGuard } from '@guards/guest.guard';

export const ROUTES = {
  PUBLIC: '/',
  CHAT: 'chat',
  SERVERS: 'servers',
  DMS: 'dms',
  ACTIVITY: 'activity',
};

export const routes: Routes = [
  {
    path: '',
    loadComponent: () => import('@pages/landing/landing.page').then((m) => m.LandingPage),
    canActivate: [guestGuard],
  },
  {
    path: ROUTES.CHAT,
    loadComponent: () => import('@pages/root-chat/root-chat.page').then((m) => m.RootChat),
    children: [
      {
        path: ROUTES.SERVERS,
        children: [
          {
            path: '',
            loadComponent: () =>
              import('@components/servers/server-channels/server-channels').then(
                (m) => m.ServerChannels,
              ),
            outlet: 'left-sidebar',
          },
        ],
      },
      {
        path: ROUTES.DMS,
        children: [
          {
            path: '',
            loadComponent: () => import('@components/chats/dm-list/dm-list').then((m) => m.DmList),
            outlet: 'left-sidebar',
          },
        ],
      },
      {
        path: ROUTES.ACTIVITY,
        children: [
          {
            path: '',
            loadComponent: () =>
              import('@components/activity/activity').then((m) => m.ActivityList),
            outlet: 'left-sidebar',
          },
        ],
      },
      { path: '', redirectTo: ROUTES.ACTIVITY, pathMatch: 'full' },
    ],
  },
  // Every component on one page, in development only.
  ...(isDevMode()
    ? [
        {
          path: 'design',
          loadComponent: () => import('@pages/design/design.page').then((m) => m.DesignPage),
        },
      ]
    : []),
  {
    path: '**',
    loadComponent: () => import('@pages/not-found/not-found.page').then((m) => m.NotFound),
  },
];
