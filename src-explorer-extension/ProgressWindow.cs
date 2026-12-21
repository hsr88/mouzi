using System.Windows.Forms;

namespace Mouzi.ExplorerExtension;

internal sealed class ProgressWindow
{
    private readonly TaskCompletionSource _shown = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly TaskCompletionSource _closed = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private Form? _form;
    private bool _allowClose;

    private ProgressWindow()
    {
    }

    /// <summary>
    /// Shows a window with an indeterminate progress bar on a separate thread.
    /// Call CloseAsync when the background operation finishes.
    /// </summary>
    public static ProgressWindow Show(string message)
    {
        var window = new ProgressWindow();
        var thread = new Thread(() => window.Run(message))
        {
            IsBackground = true,
            Name = "Mouzi rule progress",
        };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        window._shown.Task.GetAwaiter().GetResult();
        return window;
    }

    public async Task CloseAsync()
    {
        var form = _form;
        if (form is not null && !form.IsDisposed)
        {
            try
            {
                form.BeginInvoke((Action)(() =>
                {
                    _allowClose = true;
                    form.Close();
                }));
            }
            catch (InvalidOperationException)
            {
                // The UI thread may already be closing the window.
            }
        }

        await _closed.Task.ConfigureAwait(false);
    }

    private void Run(string message)
    {
        try
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);

            var form = new Form
            {
                Text = "Mouzi",
                ClientSize = new Size(480, 108),
                FormBorderStyle = FormBorderStyle.FixedDialog,
                StartPosition = FormStartPosition.CenterScreen,
                ShowInTaskbar = false,
                TopMost = true,
                ControlBox = false,
                MinimizeBox = false,
                MaximizeBox = false,
            };
            _form = form;

            form.Controls.Add(new Label
            {
                AutoEllipsis = true,
                Location = new Point(18, 17),
                Size = new Size(444, 28),
                Text = message,
                TextAlign = ContentAlignment.MiddleLeft,
            });
            form.Controls.Add(new ProgressBar
            {
                Location = new Point(18, 61),
                Size = new Size(444, 18),
                Style = ProgressBarStyle.Marquee,
                MarqueeAnimationSpeed = 30,
            });
            form.FormClosing += (_, eventArgs) =>
            {
                if (!_allowClose)
                {
                    eventArgs.Cancel = true;
                }
            };
            form.Shown += (_, _) => _shown.TrySetResult();
            form.FormClosed += (_, _) => _closed.TrySetResult();
            _ = form.Handle;
            Application.Run(form);
            _closed.TrySetResult();
        }
        catch (Exception error)
        {
            _shown.TrySetException(error);
            _closed.TrySetException(error);
        }
    }
}
