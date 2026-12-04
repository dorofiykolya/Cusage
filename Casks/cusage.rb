cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.13.0"
  sha256 arm:   "016878e577551553367af23ac55a0f37f0e1b25fd3fc3c6a424f8660b23d2de4",
         intel: "a1192b704e878c565c6138fdf734042a0714f336151a19d92f6a5d5b96806412"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
