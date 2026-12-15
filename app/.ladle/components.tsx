// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
import type { GlobalProvider } from '@ladle/react';
import '../src/App.css';

// Each story renders its own light / dark / high-contrast columns.
export const Provider: GlobalProvider = ({ children }) => <>{children}</>;
