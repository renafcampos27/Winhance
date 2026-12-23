using System;
using Winhance.Core.Features.Common.Enums;

namespace Winhance.Core.Features.Common.Interfaces;

/// <summary>Tracks the transition between live system editing and configuration review.</summary>
public interface IApplicationModeService
{
    WinhanceMode CurrentMode { get; }
    event EventHandler? ModeChanged;
    void EnterNormalMode();
}
