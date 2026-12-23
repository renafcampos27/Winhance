using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;

namespace Winhance.Infrastructure.Tests.Services;

public class VersionServiceTests
{
    private readonly VersionService _service = new(new Mock<ILogService>().Object);

    [Fact]
    public void GetCurrentVersion_ReturnsNonNullVersionInfo()
    {
        // Act
        var result = _service.GetCurrentVersion();

        // Assert — the method always returns a non-null VersionInfo, even in a test runner
        // context where the assembly version may not be a valid date-based tag.
        // In such cases VersionInfo.FromTag may return a default record with Version = "".
        result.Should().NotBeNull();
    }

    [Fact]
    public void GetCurrentVersion_CalledTwice_ReturnsSameResult()
    {
        // Act — calling multiple times should be deterministic
        var first = _service.GetCurrentVersion();
        var second = _service.GetCurrentVersion();

        // Assert
        first.Version.Should().Be(second.Version);
        first.ReleaseDate.Should().Be(second.ReleaseDate);
    }

}
