using System.Runtime.InteropServices;
using FluentAssertions;
using Winhance.UI.Features.Common.Helpers;
using Xunit;

namespace Winhance.UI.Tests.Helpers;

public class Win32FileDialogHelperTests
{
    [Fact]
    public void SaveDialog_SuccessIsAccepted()
        => Win32FileDialogHelper.IsSaveDialogAccepted(0).Should().BeTrue();

    [Fact]
    public void SaveDialog_CancelIsNotAnError()
        => Win32FileDialogHelper.IsSaveDialogAccepted(unchecked((int)0x800704C7)).Should().BeFalse();

    [Fact]
    public void SaveDialog_NativeFailureIsReportedInsteadOfSilentCancel()
    {
        Action show = () => Win32FileDialogHelper.IsSaveDialogAccepted(unchecked((int)0x80004005));
        show.Should().Throw<COMException>();
    }
}
