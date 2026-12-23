using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Media;
using Winhance.UI.Features.SoftwareApps.ViewModels;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.SoftwareApps.Models;
using Winhance.UI.Features.Common.Interfaces;
using Moq;

sealed class Probe : Winhance.UI.App
{
    static readonly string Output = Environment.GetEnvironmentVariable("STUDY_LOG")!;
    [STAThread]
    static void Main()
    {
        using var guard=File.Open(@"C:\ProgramData\Winhance\Logs\WinhanceStartupLog.txt",FileMode.Open,FileAccess.Read,FileShare.Read);
        WinRT.ComWrappersSupport.InitializeComWrappers();
        Application.Start(_ => {
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(DispatcherQueue.GetForCurrentThread()));
            new Probe();
        });
    }

    static async Task Frame()
    {
        var t = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        void Render(object? sender, object args) { CompositionTarget.Rendering -= Render; t.TrySetResult(); }
        CompositionTarget.Rendering += Render;
        await t.Task.WaitAsync(TimeSpan.FromSeconds(8));
    }

    protected override async void OnLaunched(LaunchActivatedEventArgs args)
    {
        try
        {
            
            var window = new Window { Title = "Winhance · WinUI" };
            var grid = new Grid { Padding = new Thickness(16), RowSpacing = 8 };
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition());
            var search = new TextBox { Header = "Procurar" };
            var apps = Enumerable.Range(1, 300).Select(i => $"Aplicação {i:D3}").ToArray();
            var list = new ListView { ItemsSource = apps };
            AutomationProperties.SetName(search, "Procurar");
            AutomationProperties.SetName(list, "Aplicações");
            search.TextChanged += (_, _) => list.ItemsSource = apps.Where(s => s.Contains(search.Text)).ToArray();
            grid.Children.Add(search);
            Grid.SetRow(list, 1);
            grid.Children.Add(list);
            window.Content = grid;
            window.AppWindow.MoveAndResize(new Windows.Graphics.RectInt32(-6000,-4000,800,600));
            window.AppWindow.Show(false);
            await Frame(); await Frame();
            if (list.Items.Count != 300) throw new Exception("Initial count");
            search.Text = "012";
            await Frame(); await Frame();
            list.SelectedIndex = 0;
            if (list.Items.Count != 1 || (string)list.SelectedItem != "Aplicação 012") throw new Exception("Selection");
            search.Text = "";
            await Frame(); await Frame();
            if (list.Items.Count != 300) throw new Exception("Reset");
            File.WriteAllText(Output, $"ready {WinRT.Interop.WindowNative.GetWindowHandle(window)}");
            await Task.Delay(3200);
            if (Environment.GetEnvironmentVariable("CHECK_ICONS") == "1") CheckIcons();
            GC.KeepAlive(window);
            Environment.Exit(0);
        }
        catch (Exception e) { File.AppendAllText(Output, " error " + e); Environment.Exit(1); }
    }

    static void CheckIcons()
    {
        var temp = Directory.CreateTempSubdirectory("WinUI-icons-");
        var theme = new Mock<IThemeService>();
        var dispatcher = new Mock<IDispatcherService>();
        dispatcher.Setup(d => d.RunOnUIThread(It.IsAny<Action>())).Callback<Action>(a => a());
        var path = Path.Combine(temp.FullName, "app.png");
        using var vm = new AppItemViewModel(new ItemDefinition { Id="test", Name="Test", Description="", IconPath=path },
            Mock.Of<ILocalizationService>(), dispatcher.Object, theme.Object);
        try
        {
            File.Copy(@"Assets\AppIcons\winhance-rocket-black-transparent-bg.png",path);
            foreach (var t in new[] { ElementTheme.Light, ElementTheme.Dark })
            {
                theme.Setup(x => x.GetEffectiveTheme()).Returns(t);
                if (vm.IconSource!.UriSource.LocalPath != path) throw new Exception("Primary");
                var sibling = Path.ChangeExtension(path, t == ElementTheme.Light ? "light.png" : "dark.png");
                File.Copy(path, sibling);
                vm.NotifyIconChanged();
                if (vm.IconSource!.UriSource.LocalPath != sibling || !ReferenceEquals(vm.IconSource,vm.IconSource))
                    throw new Exception("Variant");
            }
            File.AppendAllText(Output, " icons-ok");
        }
        finally
        {
            foreach (var file in temp.GetFiles()) file.Delete();
            temp.Delete();
        }
    }
}

